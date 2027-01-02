// Also bundled in Auto MIDI Player's private MuseScore WebView. Keep the
// adapter self-contained. Only normalized AMP data may leave the browser.
export default function createReader(fetchImpl, libreScore) {
  const origin = 'https://musescore.com';
  const browse = '/sheetmusic/interactive';
  const validId = id => typeof id === 'string' && /^[1-9]\d{0,9}-[1-9]\d{0,9}$/.test(id);
  const yes = v => v === 1 || v === true;
  const entities = { amp: '&', quot: '"', apos: "'", '#039': "'", '#39': "'", lt: '<', gt: '>' };
  const display = { ...entities, ndash: '–', mdash: '—', nbsp: ' ', rsquo: '’', lsquo: '‘', hellip: '…' };
  function clean(v) {
    if (typeof v !== 'string') return '';
    return v.replace(/\[\/?b\]/gi, '').replace(/&(#?\w+);/g, (raw, key) => {
      if (Object.hasOwn(display, key)) return display[key];
      const code = /^#\d+$/.test(key) ? Number(key.slice(1)) : NaN;
      return code >= 32 && code <= 0x10ffff ? String.fromCodePoint(code) : raw;
    }).trim().slice(0, 512);
  }

  // The data attribute name changes between page builds. Never evaluate
  // page scripts, or pass on the rest of the site's configuration or store.
  function pageData(html) {
    const match = /\bdata-[\w-]+="(\{&quot;config&quot;:[^"]+)"/.exec(html);
    if (!match) throw Error('Missing MuseScore page data');
    const json = match[1].replace(/&(quot|amp|apos|#0?39|lt|gt);/g, (_, key) => entities[key]);
    const data = JSON.parse(json)?.store?.page?.data;
    if (!data) throw Error('Invalid MuseScore page');
    return data;
  }

  async function read(url, signal, limit, headers, scoreId) {
    const response = await fetchImpl(url, { mode: 'same-origin', redirect: scoreId ? 'manual' : 'error', signal, headers });
    // Some /user/<owner>/scores/<id> paths redirect to a named profile.
    // Only accept a canonical path for the same score on MuseScore itself.
    if (scoreId && (response.redirected || [301, 302, 303, 307, 308].includes(response.status))) {
      const location = response.redirected ? response.url : response.headers.get('location');
      const target = new URL(location, origin);
      if (target.origin !== origin || target.username || target.password || target.search || target.hash ||
          !new RegExp('^/[\\w.-]+/scores/' + scoreId + '$').test(target.pathname)) {
        await response.body?.cancel();
        throw Error('Invalid MuseScore redirect');
      }
      if (!response.redirected) {
        await response.body?.cancel();
        return read(target, signal, limit);
      }
    }
    if (!response.ok) {
      await response.body?.cancel();
      const verificationRequired = response.status === 403 && response.headers.get('cf-mitigated') === 'challenge';
      throw Object.assign(Error('MuseScore returned HTTP ' + response.status), {
        httpStatus: response.status, verificationRequired
      });
    }
    let size = 0, text = '';
    const decoder = new TextDecoder();
    const reader = response.body.getReader();
    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > limit) {
        await reader.cancel();
        throw Error('MuseScore response too large');
      }
      text += decoder.decode(value, { stream: true });
    }
    return text + decoder.decode();
  }

  function normalize(score, expectedId) {
    const id = (score?.user?.id ?? score?.user_id) + '-' + score?.id;
    const title = clean(score?.title);
    if (!validId(id) || !title || (expectedId && id !== expectedId)) throw Error('Invalid MuseScore score identity');

    const details = [];
    const add = (label, value) => { if (value) details.push({ label, value }); };
    add('Artist', clean(score.composer_name) || clean(score.artist_name));
    add('Uploader', clean(score.user?.name));
    add('Score type', yes(score.is_official) ? 'Official' : 'Community');
    add('Duration', clean(score.duration));
    for (const [key, label] of [['hits', 'Views'], ['favorite_count', 'Likes'], ['download_count', 'Downloads']]) {
      if (Number.isSafeInteger(score[key]) && score[key] >= 0) add(label, String(score[key]));
    }
    if (Number.isSafeInteger(score.date_created) && score.date_created > 0 && score.date_created < 1e11) {
      add('Uploaded', new Date(score.date_created * 1000).toISOString().slice(0, 10));
    }
    add('License', clean(score.license));
    const image = score.thumbnails?.medium;
    const artwork = typeof image === 'string' && image.length <= 2048 &&
      /^https:\/\/cdn\.ustatik\.com\/musescore\/scoredata\/[\w/-]+\/score_0\.png(?:@\d+x\d+)?(?:\?[^#\s]*)?$/.test(image)
      ? image : undefined;
    const names = list => Array.isArray(list)
      ? [...new Set(list.slice(0, 32).map(v => clean(v?.name ?? v)).filter(Boolean))] : [];
    // Both actions can be requested for any interactive score. Resolve the
    // MIDI on demand instead of inferring availability from catalog labels.
    return { id, title, artwork, details, tags: names(score.tags), instruments: names(score.instruments),
      cardTags: ['downloads', 'tracks'], canPreview: true, canDownload: true };
  }

  async function list(page = 0, q = '', field = null, timeout = 12000) {
    if (!Number.isInteger(page) || page < 0 || page >= 100 || typeof q !== 'string' || q.length > 200 ||
        ![null, 'artist', 'uploader', 'arranger'].includes(field)) throw Error('Invalid MuseScore query');
    if (field === 'arranger') return { items: [], nextCursor: null };
    const url = new URL(q ? '/sheetmusic?score_format=interactive' : browse, origin);
    if (page) url.searchParams.set('page', String(page + 1));
    if (q) {
      url.searchParams.set('text', q);
      // MuseScore redirects form-encoded searches to RFC 3986 spelling.
      // Normalize after adding all parameters so literal plus signs stay %2B.
      url.search = url.search.replaceAll('+', '%20').replaceAll('*', '%2A').replaceAll('%7E', '~');
    }
    const data = pageData(await read(url, AbortSignal.timeout(timeout), 4 * 1024 * 1024));
    const { totalCount, defaultPageSize } = data.pagination ?? {};
    if (!Array.isArray(data.scores) || data.scores.length > 100 || defaultPageSize !== 20 ||
        !Number.isSafeInteger(totalCount) || totalCount < 0 || Number(data.query_page) !== page + 1) {
      throw Error('Invalid MuseScore catalog');
    }
    // Promoted rows can ignore the site's format filter. A PDF export on
    // an interactive score is distinct from a PDF-only listing.
    const items = data.scores.filter(s => !yes(s?.is_pdf)).map(s => normalize(s)).filter(item => {
      if (!field) return true;
      const value = item.details.find(d => d.label.toLowerCase() === field)?.value.toLowerCase();
      return field === 'artist' ? value?.includes(q.toLowerCase()) : value === q.toLowerCase();
    });
    const more = data.scores.length && page < 99 && (page + 1) * defaultPageSize < totalCount;
    return { items, nextCursor: more ? String(page + 1) : null, totalCount };
  }

  async function lookup(id, media = false) {
    if (!validId(id)) throw Error('Invalid MuseScore ID');
    const [user, number] = id.split('-');
    const url = new URL('/user/' + user + '/scores/' + number, origin);
    const signal = AbortSignal.timeout(media ? 25000 : 12000);
    let html;
    try {
      html = await read(url, signal, 4 * 1024 * 1024, undefined, number);
    } catch (error) {
      if (error.httpStatus === 404) return null;
      throw error;
    }
    const data = pageData(html);
    if (yes(data.score?.is_pdf)) return null;
    const item = normalize(data.score, id);
    if (!media) return item;
    // Respect an explicit access denial on the current score page.
    if (yes(data.is_blocked) || yes(data.score.is_blocked) ||
        yes(data.is_download_limited) || yes(data.score_blocked_by_country)) return null;

    // LibreScore requests the score page, static client scripts (as text)
    // and the MIDI file descriptor. Keep every request on this score's origin.
    let requests = 0;
    const resolve = libreScore(() => async (input, init) => {
      const target = new URL(input, origin);
      if (target.href === url.href) return new Response(html);
      if (target.origin !== origin || target.username || target.password || target.hash || ++requests > 12) {
        throw Error('Invalid LibreScore request');
      }
      if (/^\/static\/public\/build\/musescore(?:_es6)?\/\d+\/[\w.~_-]+\.js$/.test(target.pathname)) {
        return new Response(await read(target, signal, 12 * 1024 * 1024));
      }
      if (target.pathname !== '/api/jmuse' || target.searchParams.get('id') !== number ||
          target.searchParams.get('type') !== 'midi' || target.searchParams.get('index') !== '0') {
        throw Error('Invalid LibreScore endpoint');
      }
      const descriptor = JSON.parse(await read(target, signal, 64 * 1024, init?.headers));
      // LibreScore expects an info object, including when no link is available.
      return Response.json({ info: descriptor?.info ?? {} });
    });
    const link = await resolve(Number(number), url.href);
    if (!link) return null;
    const result = new URL(link);
    if (result.origin !== 'https://s3w.musescore.com' || result.username || result.password || result.hash ||
        !/^\/musescore\.scoredata\/[\w/-]+\/score\.mid$/.test(result.pathname) || result.href.length > 8192) {
      throw Error('Invalid LibreScore MIDI URL');
    }
    return result.href;
  }

  return { validId, list, lookup };
}
