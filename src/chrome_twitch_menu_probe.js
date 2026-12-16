(()=>{
  if (location.protocol !== 'https:' || location.hostname !== 'www.twitch.tv' || !['','443'].includes(location.port))
    return JSON.stringify({version:1,scope:'rejected'});
  const visible = e => !!e && e.getClientRects().length > 0 && getComputedStyle(e).visibility === 'visible';
  const bucket = n => n < 2 ? n : '2+';
  const all = selector => [...document.querySelectorAll(selector)].filter(visible);
  const toggle = all('button[data-a-target="user-menu-toggle"]');
  const profile = all('a[data-a-target="user-menu-profile"][href]');
  const controls = all('a,button,[role="menuitem"]');
  const text = (e, pattern) => pattern.test(e.textContent.trim());
  const channel = controls.filter(e => text(e, /^channel$/i));
  const dashboard = controls.filter(e => text(e, /^creator dashboard$/i));
  const exit = controls.filter(e => text(e, /^(log out|sair|desconectar)$/i));
  const menus = all('[role="menu"]');
  const output = {version:1,scope:'official-origin',counts:{toggle:bucket(toggle.length),profile:bucket(profile.length),channel:bucket(channel.length),dashboard:bucket(dashboard.length),exit:bucket(exit.length),menus:bucket(menus.length)}};
  if (toggle.length !== 1 || channel.length !== 1 || dashboard.length !== 1 || exit.length !== 1) return JSON.stringify(output);
  const button = toggle[0];
  const lca = nodes => {
    for (let p=nodes[0]; p; p=p.parentElement) if (nodes.every(n => p.contains(n))) return p;
    return null;
  };
  const distance = (child,parent) => { let d=0; for (let p=child; p; p=p.parentElement,d++) if (p===parent) return d; return null; };
  const panel = lca([channel[0],dashboard[0],exit[0]]);
  const shared = panel && lca([button,panel]);
  const category = e => !e ? 'none' : ['BODY','HTML','HEADER','NAV','MAIN','SECTION'].includes(e.tagName) ? e.tagName.toLowerCase() : 'other';
  const bounded = n => n === null ? null : n <= 8 ? n : '9+';
  const id = button.getAttribute('id');
  const aria = button.getAttribute('aria-controls');
  const target = aria && !/\s/.test(aria) ? document.getElementById(aria) : null;
  const targetCount = aria && !/\s/.test(aria) ? [...document.querySelectorAll('[id]')].filter(e => e.getAttribute('id') === aria).length : 0;
  const labels = panel && panel.getAttribute('aria-labelledby');
  output.relation = {
    expanded: button.getAttribute('aria-expanded') === 'true',
    controls_present: !!aria, controls_resolved: !!target, controls_id_count: bucket(targetCount),
    controls_contains_panel: !!(target && panel && target.contains(panel)),
    labelledby_toggle: !!(id && labels && labels.split(/\s+/).includes(id)),
    profile_is_channel: profile.length === 1 && profile[0] === channel[0],
    panel_is_menu: !!(panel && panel.getAttribute('role') === 'menu'),
    panel_contains_toggle: !!(panel && panel.contains(button)),
    panel_kind: category(panel), common_kind: category(shared),
    common_toggles: bucket(shared ? toggle.filter(e => shared.contains(e)).length : 0),
    common_menus: bucket(shared ? menus.filter(e => shared.contains(e)).length : 0),
    toggle_to_common: bounded(shared ? distance(button,shared) : null),
    panel_to_common: bounded(shared ? distance(panel,shared) : null)
  };
  return JSON.stringify(output);
})()
