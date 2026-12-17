/* my-server 应用中心：根据共享应用目录渲染应用卡片。 */
(() => {
  'use strict';

  const apps = Array.isArray(window.MyServerApps) ? window.MyServerApps : [];

  function escapeHtml(value) {
    return String(value)
      .replaceAll('&', '&amp;')
      .replaceAll('<', '&lt;')
      .replaceAll('>', '&gt;')
      .replaceAll('"', '&quot;');
  }

  function tagHtml(tag) {
    return `<span class="portal-tag">${escapeHtml(tag)}</span>`;
  }

  function appCard(app) {
    const available = app.status === 'available' && app.href;
    const accent = app.accent === 'orange' ? 'orange' : 'lime';
    const content = `
      <span class="portal-app-mark accent-${accent}" aria-hidden="true">${escapeHtml(app.mark || 'A')}</span>
      <span class="portal-app-body">
        <span class="portal-app-meta">
          <span class="portal-app-en">${escapeHtml(app.en || app.id || '')}</span>
          <span class="portal-status${available ? ' is-ready' : ''}">${available ? '可用' : '筹备中'}</span>
        </span>
        <strong class="portal-app-name">${escapeHtml(app.name)}</strong>
        <span class="portal-app-tagline">${escapeHtml(app.tagline || '')}</span>
        <span class="portal-app-desc">${escapeHtml(app.description || '')}</span>
        <span class="portal-tags">${(app.tags || []).map(tagHtml).join('')}</span>
      </span>
      <span class="portal-app-arrow" aria-hidden="true">${available ? '进入 →' : '即将上线'}</span>`;

    if (available) {
      return `<a class="portal-app-card" href="${escapeHtml(app.href)}">${content}</a>`;
    }
    return `<div class="portal-app-card is-disabled" aria-disabled="true">${content}</div>`;
  }

  function render() {
    const grid = document.getElementById('apps-grid');
    if (!grid) return;
    const cards = apps.map(appCard).join('');
    grid.innerHTML = `
      ${cards}
      <article class="portal-app-card portal-app-next" aria-label="接入新应用">
        <span class="portal-app-mark accent-ghost" aria-hidden="true">＋</span>
        <span class="portal-app-body">
          <span class="portal-app-meta">
            <span class="portal-app-en">NEXT</span>
            <span class="portal-status">扩展位</span>
          </span>
          <strong class="portal-app-name">下一个应用</strong>
          <span class="portal-app-tagline">按约定接入即可</span>
          <span class="portal-app-desc">新增 <code>src/apps/&lt;app&gt;</code> 与 <code>web/&lt;app&gt;</code>，使用统一账号与导航栏。</span>
        </span>
      </article>`;
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', render, { once: true });
  } else {
    render();
  }
})();
