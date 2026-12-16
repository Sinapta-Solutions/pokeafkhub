(() => {
  const expected = __KICK_EXPECTED__;
  const rects = __KICK_RECTS__;
  const allowed = () => location.origin === expected.origin && location.pathname === expected.path;
  if (!allowed()) { window.__kickFitGuard?.cleanup('route-changed'); return 'wrong-document'; }
  if (!globalThis.navigation?.currentEntry) return 'route-guard-unavailable';
  if (window.__kickFitGuard) return window.__kickFitGuard.active ? window.__kickFitGuard.update(rects) : 'revoked';
  let settings;
  const enclosure = document.querySelector('.under-header');
  const main = enclosure?.querySelector(':scope > main');
  const chat = enclosure?.querySelector('#channel-chatroom');
  const video = main?.querySelector('#injected-channel-player');
  const frame = video?.parentElement;
  if (!main || !chat || !video || !frame?.classList.contains('group/frame') ||
      !chat.closest('.under-header')?.isSameNode(enclosure) ||
      document.querySelectorAll('#injected-channel-player').length !== 1 ||
      document.querySelectorAll('#channel-chatroom').length !== 1) return 'unsupported-tree';
  // Keep the public page intact if this is not the navigation measured in this fixture.
  const selector = 'nav.fixed:has(input[data-testid="search"]):has(button[data-testid="login"])';
  const headers = [...document.querySelectorAll(selector)].filter(e => e.getBoundingClientRect().height > 0);
  if (headers.length !== 1 || headers[0].contains(enclosure) ||
      headers[0].matches(':focus-within') ||
      headers[0].querySelector('[role="alert"],[role="alertdialog"],[role="dialog"],dialog,[aria-live]')) {
    return 'unsupported-header';
  }
  const sidebar = document.querySelector('#sidebar-wrapper');
  if (sidebar && (document.querySelectorAll('#sidebar-wrapper').length !== 1 ||
      sidebar.contains(enclosure) || sidebar.matches(':focus-within') ||
      !sidebar.querySelector('[data-testid="sidebar-following"]') ||
      sidebar.querySelector('[role="alert"],[role="alertdialog"],[role="dialog"],dialog,[aria-live]'))) {
    return 'unsupported-sidebar';
  }
  const origin = enclosure.getBoundingClientRect();
  const originX = origin.left;
  const originY = origin.top;
  const header = headers[0];
  const state = { active: true, reason: '', cleanupCount: 0, style: null };
  const hidden = [header, ...(sidebar ? [sidebar] : [])].map(node => ({ node, animation: null }));
  const initialDocument = document;
  const navObserver = new MutationObserver(() => cleanup('navigation-mutation'));
  const treeObserver = new MutationObserver(records => {
    const removed = records.some(record => [...record.removedNodes].some(node =>
      node === header || node === sidebar || node.contains?.(header) || (sidebar && node.contains?.(sidebar))));
    if (removed || !header.isConnected || (sidebar && !sidebar.isConnected)) cleanup('navigation-replaced');
  });
  const onRoute = event => {
    if (!event.isTrusted) return;
    let next;
    try { next = new URL(navigation.currentEntry?.url); } catch (_) { cleanup('route-changed'); return; }
    if (next.origin !== expected.origin || next.pathname !== expected.path) cleanup('route-changed');
  };
  const onPageHide = event => { if (event.isTrusted) cleanup('document-hidden'); };
  const onFocus = event => {
    if (header.contains(event.target) || sidebar?.contains(event.target)) cleanup('navigation-focus');
  };
  function cleanup(reason) {
    if (!state.active) return;
    state.active = false;
    state.reason = reason;
    state.cleanupCount++;
    navObserver.disconnect();
    treeObserver.disconnect();
    initialDocument.removeEventListener('focusin', onFocus, true);
    navigation.removeEventListener('currententrychange', onRoute);
    removeEventListener('pagehide', onPageHide);
    if (state.style?.ownerDocument === initialDocument) state.style.remove();
    for (const item of hidden) item.animation?.cancel();
    window.webkit?.messageHandlers?.pokehubChannelFit?.postMessage('revoked');
  }
  state.cleanup = cleanup;
  window.__kickFitGuard = state;
  navObserver.observe(header, {subtree:true, childList:true, attributes:true, attributeOldValue:true, characterData:true});
  if (sidebar) navObserver.observe(sidebar, {subtree:true, childList:true, attributes:true, attributeOldValue:true, characterData:true});
  treeObserver.observe(initialDocument, {subtree:true, childList:true});
  initialDocument.addEventListener('focusin', onFocus, true);
  navigation.addEventListener('currententrychange', onRoute);
  addEventListener('pagehide', onPageHide);
  try {
    for (const item of hidden) {
      item.animation = item.node.animate([{visibility:'hidden'}, {visibility:'hidden'}],
        {duration:1, fill:'both'});
      item.animation.finish();
    }
  } catch (_) {
    cleanup('setup-unavailable');
    return 'setup-unavailable';
  }
  if (navObserver.takeRecords().length || hidden.some(item =>
      getComputedStyle(item.node).visibility !== 'hidden')) {
    cleanup('setup-invalidated');
    return 'setup-invalidated';
  }
  settings = document.createElement('style');
  state.style = settings;
  settings.id = 'pk-fit-private';
  const C = '.under-header:has(> main #injected-channel-player):has(#channel-chatroom)';
  const P = C + ' > main';
  const Q = C + ' > div:has(#channel-chatroom)';
  state.update = r => {
    if (!state.active || !allowed()) { cleanup('route-changed'); return 'revoked'; }
    if (!Array.isArray(r) || r.length !== 10 || r.some(n => !Number.isFinite(n)) ||
        r[0] <= 0 || r[1] <= 0 || r[2] !== 0 || r[3] < 0 || r[4] <= 0 || r[5] <= 0 ||
        r[6] < r[2] + r[4] || r[7] !== 0 || r[8] <= 0 || r[9] <= 0 ||
        r[6] + r[8] > r[0] || Math.max(r[3] + r[5], r[7] + r[9]) > r[1]) {
      cleanup('unsupported-geometry'); return 'unsupported-geometry';
    }
    const sx = innerWidth / r[0], sy = innerHeight / r[1];
    if (!(sx > 0 && sy > 0 && Number.isFinite(sx) && Number.isFinite(sy))) {
      cleanup('unsupported-viewport'); return 'unsupported-viewport';
    }
    const x = n => (n * sx) + 'px', y = n => (n * sy) + 'px';
    settings.textContent = [
      C + '{position:relative; left:'+(-originX)+'px; top:'+(-originY)+'px; width:100vw!important; min-width:100vw!important; height:100vh!important; max-height:none!important; box-sizing:border-box}',
      P + '{flex:none!important; width:'+x(r[4])+'!important; height:'+y(r[5])+'!important; margin-block-start:'+y(r[3])+'}',
      P + ' .group\\/frame:has(> #injected-channel-player){width:'+x(r[4])+'!important;height:'+y(r[5])+'!important;max-height:none!important;margin:0!important}',
      P + ' #injected-channel-player{width:100%!important;height:100%!important}',
      Q + '{flex:0 0 '+x(r[8])+'!important;width:'+x(r[8])+'!important;height:'+y(r[9])+'!important;margin:0 0 0 '+x(r[6]-r[4])+'!important}',
      Q + ' #channel-chatroom{width:100%!important;height:100%!important}'
    ].join('\n');
    return 'applied';
  };
  const result = state.update(rects);
  if (result !== 'applied') return result;
  document.head.append(settings);
  return 'applied';
})()
