// Called only on the reviewed MuseScore catalog page in AMP's private WebView.
// Only the small normalized result crosses into AMP. No browser state is sent to the add-on.
(params, createReader, libreScore) => {
  if (location.origin !== 'https://musescore.com' || location.pathname !== '/sheetmusic/interactive' ||
      document.contentType !== 'text/html' || !document.querySelector('.js-page.react-container')) {
    return { started: false };
  }
  delete window.__ampResult;
  (async () => {
    // Browser manual redirects hide the destination. In same-origin mode
    // the browser refuses off-site redirects and the reader checks the final path.
    const reader = createReader((url, options) => fetch(url, {
      ...options, redirect: options.redirect === 'manual' ? 'follow' : 'error'
    }), libreScore);
    let result;
    switch (params.action) {
      case 'probe':
      case 'list': {
        const { items, nextCursor, totalCount } = await reader.list(params.page, params.q, params.field);
        result = params.action === 'probe' ? { catalogItems: totalCount } : { items, nextCursor };
        break;
      }
      case 'details':
        result = await reader.lookup(params.id);
        break;
      case 'media': {
        const url = await reader.lookup(params.id, true);
        if (url) result = { url };
        break;
      }
      default:
        throw Error('Invalid MuseScore request');
    }
    if (!result) return { status: 404, data: '' };
    const bytes = new TextEncoder().encode(JSON.stringify(result));
    const parts = [];
    for (let i = 0; i < bytes.length; i += 8192) {
      parts.push(String.fromCharCode(...bytes.subarray(i, i + 8192)));
    }
    return { status: 200, data: btoa(parts.join('')) };
  })().then(result => { window.__ampResult = result; }, error => {
    window.__ampResult = {
      status: error.httpStatus ?? 502,
      marker: error.verificationRequired ? 'challenge' : null,
      data: ''
    };
  });
  return { started: true };
}
