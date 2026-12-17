/* my-server 通用导航栏：渲染到页面中的 #app-nav 挂载点。 */
(() => {
  'use strict';

  const apps = Array.isArray(window.MyServerApps) ? window.MyServerApps : [];

  function normalizePath(pathname) {
    if (!pathname) return '/';
    if (pathname.length > 1 && pathname.endsWith('/')) {
      return pathname.slice(0, -1);
    }
    return pathname;
  }

  function isActive(href, currentPath) {
    const target = normalizePath(href);
    const current = normalizePath(currentPath);
    if (target === '/') return current === '/';
    return current === target || current.startsWith(`${target}/`);
  }

  function escapeHtml(value) {
    return String(value)
      .replaceAll('&', '&amp;')
      .replaceAll('<', '&lt;')
      .replaceAll('>', '&gt;')
      .replaceAll('"', '&quot;');
  }

  function render() {
    const mount = document.getElementById('app-nav');
    if (!mount) return;

    const currentPath = window.location.pathname;
    const appLinks = apps
      .filter((app) => app.href)
      .map((app) => {
        const active = isActive(app.href, currentPath);
        const status = app.status === 'available' ? '' : '<span class="ms-nav-soon">筹备中</span>';
        return `
          <a class="ms-nav-link${active ? ' is-active' : ''}" href="${escapeHtml(app.href)}"${
            active ? ' aria-current="page"' : ''
          }>
            <span>${escapeHtml(app.name)}</span>
            <small>${escapeHtml(app.en || app.tagline || '')}</small>
            ${status}
          </a>`;
      })
      .join('');

    const homeActive = isActive('/', currentPath);

    mount.innerHTML = `
      <header class="ms-nav">
        <div class="ms-nav-inner">
          <a class="ms-nav-brand" href="/" aria-label="my-server 首页">
            <span class="ms-nav-mark" aria-hidden="true">M</span>
            <span class="ms-nav-brand-text">
              <strong>my-server</strong>
              <small>PERSONAL APP HUB</small>
            </span>
          </a>
          <nav class="ms-nav-links" aria-label="应用导航">
            <a class="ms-nav-link ms-nav-home${homeActive ? ' is-active' : ''}" href="/"${
              homeActive ? ' aria-current="page"' : ''
            }>首页</a>
            ${appLinks}
          </nav>
        </div>
      </header>`;
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', render, { once: true });
  } else {
    render();
  }
})();
