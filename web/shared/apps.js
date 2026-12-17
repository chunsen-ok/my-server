/* my-server 应用目录：统一导航栏与门户首页共用同一份列表。 */
(() => {
  'use strict';

  const apps = [
    {
      id: 'pushup',
      name: '撑住',
      en: 'PUSHUP',
      tagline: '每日俯卧撑打卡',
      description: '一键打卡、月历补记、连续天数与成就徽章，数据按账号加密保存。',
      href: '/pushup/',
      mark: '撑',
      accent: 'lime',
      tags: ['健康习惯', '打卡', '统计'],
      status: 'available',
    },
  ];

  window.MyServerApps = apps;
})();
