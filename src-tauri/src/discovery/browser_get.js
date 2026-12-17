// Evaluated on the source's JSON document after the site has finished verification.
// Return only the requested response, never cookies, HTML challenges, or headers.
(url, limit) => {
  if (document.contentType !== 'application/json' || location.origin !== new URL(url).origin) {
    return { started: false };
  }
  delete window.__ampResult;
  (async () => {
    const response = await fetch(url, {
      mode: 'same-origin', credentials: 'same-origin', redirect: 'error',
      referrerPolicy: 'no-referrer', cache: 'no-store', signal: AbortSignal.timeout(30000)
    });
    const status = response.status;
    if (response.headers.get('cf-mitigated') === 'challenge') {
      await response.body?.cancel();
      return { status, marker: 'challenge', data: '' };
    }
    const reader = response.body?.getReader();
    let size = 0;
    const parts = [];
    while (reader) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.length;
      if (size > limit) {
        await reader.cancel();
        throw Error('Source response too large');
      }
      for (let i = 0; i < value.length; i += 8192) {
        parts.push(String.fromCharCode(...value.subarray(i, i + 8192)));
      }
    }
    return { status, data: btoa(parts.join('')) };
  })().then(result => { window.__ampResult = result; },
            () => { window.__ampResult = { failed: true }; });
  return { started: true };
}
