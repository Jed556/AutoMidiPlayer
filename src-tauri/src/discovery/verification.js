// Runs only in the private verification window. Keep the original widget in its
// document and return only the window state to the app, never the footer values.
(origin, name) => {
  if (window !== window.top || location.origin !== origin) return;

  let interactive = false;
  let cancelled = false;
  let header;
  // A visible frame can still be doing an automatic check. Observe only the
  // interaction lifecycle sent to the host page, without accessing the frame.
  window.addEventListener('message', event => {
    if (!event.isTrusted || event.origin !== 'https://challenges.cloudflare.com' ||
        event.data?.source !== 'cloudflare-challenge') return;
    if (event.data.event === 'interactiveBegin') interactive = true;
    if (event.data.event === 'interactiveEnd') interactive = false;
  });
  window.addEventListener('keydown', event => {
    if (header && event.isTrusted && event.key === 'Escape') cancelled = true;
  });

  function visible(element) {
    if (!element || !element.getClientRects().length) return false;
    const style = getComputedStyle(element);
    return style.visibility === 'visible' && style.opacity !== '0';
  }

  function prompt() {
    // Some interstitials expose the manual control directly on the host page.
    const checkbox = document.querySelector(
      '#challenge-stage input[type="checkbox"]:enabled, #challenge-form input[type="checkbox"]:enabled'
    );
    if (visible(checkbox)) return checkbox.closest('label') || checkbox.parentElement;
    if (!interactive) return null;
    for (const selector of [
      '#turnstile-wrapper', '.cf-turnstile', 'iframe[src^="https://challenges.cloudflare.com/"]',
      '#challenge-stage', '#challenge-box', '#challenge-form', '.main-content'
    ]) {
      const element = document.querySelector(selector);
      if (visible(element)) return element;
    }
    return null;
  }

  function style(element, properties) {
    for (const [key, value] of Object.entries(properties)) {
      element.style.setProperty(key, value, 'important');
    }
  }

  function present(widget, rgb) {
    const { body, documentElement } = document;
    const light = rgb[0] > 127;
    const background = 'rgb(' + rgb.join(',') + ')';
    const footer = document.querySelector('footer, .footer, #cf-footer, .ray-id')?.innerText || '';
    const ray = footer.match(/Ray ID\s*:\s*([a-f0-9]{8,32})\b/i)?.[1];
    const ip = footer.match(/Your IP\s*:\s*([a-f0-9:.]{3,45})(?![a-f0-9:.])/i)?.[1];
    const logo = name === 'MuseScore' && document.querySelector('.header-logo svg');

    // Collapse only the surrounding page. Reparenting the widget reloads its iframe.
    for (let child = widget; child !== body; child = child.parentElement) {
      const parent = child.parentElement;
      for (const sibling of parent.children) {
        if (sibling !== child) style(sibling, { display: 'none' });
      }
      if (parent !== body) style(parent, { display: 'contents' });
    }
    style(documentElement, { background, overflow: 'auto' });
    style(body, {
      background, color: light ? '#111' : '#fff', margin: '0', padding: '12px 16px',
      'box-sizing': 'border-box', 'min-height': '100vh', height: 'auto',
      display: 'flex', 'flex-direction': 'column', 'align-items': 'center',
      'justify-content': 'safe center', gap: '16px',
      font: '13px/1.4 "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif'
    });

    header = document.createElement('div');
    style(header, {
      display: 'flex', 'align-items': 'center', 'justify-content': 'center', gap: '10px',
      width: '100%', 'font-size': '21px', 'font-weight': '650', 'overflow-wrap': 'anywhere',
      '-webkit-app-region': 'drag', 'user-select': 'none'
    });
    if (logo) {
      style(logo, { width: '24px', height: '32px', fill: light ? '#6b5dfe' : '#9d94ff' });
      header.append(logo);
    }
    header.append(name);
    body.prepend(header);
    if (name === 'BitMidi') {
      // The API interstitial can omit the normal website header. Keep the
      // source name if the same-origin wordmark is unavailable during a check.
      const wordmark = new Image(140, 35);
      wordmark.alt = name;
      wordmark.referrerPolicy = 'no-referrer';
      if (light) wordmark.style.filter = 'brightness(0)';
      wordmark.onload = () => header.replaceChildren(wordmark);
      wordmark.src = '/img/bitmidi.svg';
    }

    const details = document.createElement('div');
    style(details, {
      display: 'grid', width: '300px', 'max-width': '100%', 'text-align': 'left',
      'grid-template-columns': 'max-content minmax(0, 1fr)', gap: '4px 14px',
      'align-items': 'baseline', 'font-size': '12px', 'line-height': '18px'
    });
    for (const [label, value] of [['Ray ID', ray], ['Your IP', ip]]) {
      if (!value) continue;
      const key = document.createElement('span');
      key.textContent = label;
      style(key, { opacity: '.7' });
      const code = document.createElement('code');
      code.textContent = value;
      style(code, {
        font: '12px/18px Consolas, monospace', color: 'inherit', 'overflow-wrap': 'anywhere',
        'font-size': value.length > 36 ? '11px' : '12px',
        'user-select': 'text', '-webkit-user-select': 'text'
      });
      details.append(key, code);
    }
    if (details.childElementCount) body.append(details);
  }

  window.__ampVerification = (scorePage, rgb) => {
    if (cancelled) return 'cancelled';
    if (document.contentType === 'application/json' && !scorePage && document.readyState === 'complete') return 'ready';
    if (document.contentType !== 'text/html' || document.readyState === 'loading') return 'waiting';
    if (scorePage && document.querySelector('.js-page.react-container')) return 'ready';
    const widget = prompt();
    if (!widget) return 'waiting';
    if (rgb && !header) present(widget, rgb);
    return 'interactive';
  };
}
