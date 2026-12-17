/* 撑住 · 每日俯卧撑打卡
 * 前端交互层：数据通过 /api/pushup/v1 持久化到 Rust 后端（SQLCipher 加密 SQLite）。
 */
(() => {
  'use strict';

  // ---------------------------------------------------------------------------
  // 常量与工具
  // ---------------------------------------------------------------------------

  const DAY_NAMES = ['周日', '周一', '周二', '周三', '周四', '周五', '周六'];
  const DAY_SHORT = ['一', '二', '三', '四', '五', '六', '日'];
  const TAB_ORDER = ['today', 'history', 'badges'];
  const MILESTONES = [3, 7, 14, 21, 30, 60, 100, 200, 365];
  const PAGE_TITLES = {
    today: '撑住 · 每日俯卧撑打卡',
    history: '记录 · 撑住',
    badges: '成就 · 撑住',
  };
  const CONFETTI_COLORS = ['#C9F269', '#FF5C35', '#FFFDF6', '#FFD166', '#191C18'];
  const reduceMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  function startOfDay(date = new Date()) {
    return new Date(date.getFullYear(), date.getMonth(), date.getDate(), 12);
  }

  function addDays(date, amount) {
    const next = new Date(date.getFullYear(), date.getMonth(), date.getDate(), 12);
    next.setDate(next.getDate() + amount);
    return next;
  }

  function toKey(date) {
    const year = date.getFullYear();
    const month = String(date.getMonth() + 1).padStart(2, '0');
    const day = String(date.getDate()).padStart(2, '0');
    return `${year}-${month}-${day}`;
  }

  function fromKey(key) {
    const [year, month, day] = key.split('-').map(Number);
    return new Date(year, month - 1, day, 12);
  }

  function daysInMonth(year, month) {
    return new Date(year, month + 1, 0).getDate();
  }

  function clamp(value, min, max) {
    return Math.min(max, Math.max(min, value));
  }

  function clampReps(value) {
    return clamp(Math.round(Number(value) || 0), 5, 200);
  }

  function clampGoal(value) {
    return clamp(Math.round(Number(value) || 0), 10, 100);
  }

  function formatNumber(value) {
    return String(value).replace(/\B(?=(\d{3})+(?!\d))/g, ',');
  }

  function getGreeting(hour) {
    if (hour < 5) return '夜深了';
    if (hour < 11) return '早上好';
    if (hour < 14) return '中午好';
    if (hour < 18) return '下午好';
    return '晚上好';
  }

  function icon(name, extraClass = '') {
    return `<svg class="icon${extraClass ? ` ${extraClass}` : ''}" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><use href="#i-${name}"></use></svg>`;
  }

  function haptic(pattern = 8) {
    if (typeof navigator.vibrate !== 'function') return;
    try {
      navigator.vibrate(pattern);
    } catch {
      /* 忽略不支持或受限制的震动 */
    }
  }

  // ---------------------------------------------------------------------------
  // 日期基准与状态（快照来自后端）
  // ---------------------------------------------------------------------------

  let TODAY = startOfDay();
  let TODAY_KEY = toKey(TODAY);
  let CURRENT_MONTH_START = new Date(TODAY.getFullYear(), TODAY.getMonth(), 1, 12);

  const state = {
    goal: 30,
    records: {},
    tab: 'today',
    calMonth: new Date(TODAY.getFullYear(), TODAY.getMonth(), 1, 12),
    calAnim: null,
    sheet: null,
    lastFocus: null,
    user: null,
    mutationSeq: 0,
  };

  // ---------------------------------------------------------------------------
  // 派生统计
  // ---------------------------------------------------------------------------

  function getDerived() {
    const currentStreak = calcCurrentStreak();
    const bestStreak = calcBestStreak();
    const totals = calcTotals();
    const todayRec = state.records[TODAY_KEY] || null;

    return {
      currentStreak,
      bestStreak,
      totals,
      todayRec,
      todayDone: Boolean(todayRec),
    };
  }

  function calcCurrentStreak() {
    let cursor = state.records[TODAY_KEY] ? TODAY : addDays(TODAY, -1);
    let streak = 0;

    while (state.records[toKey(cursor)]) {
      streak += 1;
      cursor = addDays(cursor, -1);
    }

    return streak;
  }

  function calcBestStreak() {
    const keys = Object.keys(state.records).sort();
    let best = 0;
    let run = 0;
    let previous = null;

    for (const key of keys) {
      if (previous && toKey(addDays(previous, 1)) === key) run += 1;
      else run = 1;

      if (run > best) best = run;
      previous = fromKey(key);
    }

    return best;
  }

  function calcTotals() {
    const keys = Object.keys(state.records);
    let totalReps = 0;
    let maxReps = 0;

    for (const key of keys) {
      const reps = Number(state.records[key].reps) || 0;
      totalReps += reps;
      if (reps > maxReps) maxReps = reps;
    }

    return {
      days: keys.length,
      totalReps,
      maxReps,
      avg: keys.length ? Math.round(totalReps / keys.length) : 0,
    };
  }

  function calcWeekData() {
    const weekdayIndex = (TODAY.getDay() + 6) % 7; // 周一 = 0
    const monday = addDays(TODAY, -weekdayIndex);

    return Array.from({ length: 7 }, (_, index) => {
      const date = addDays(monday, index);
      const key = toKey(date);
      return {
        date,
        key,
        label: DAY_SHORT[index],
        done: Boolean(state.records[key]),
        isToday: key === TODAY_KEY,
        isFuture: key > TODAY_KEY,
      };
    });
  }

  function calcMonthStats(year, month) {
    const totalDays = daysInMonth(year, month);
    const isCurrentMonth = year === TODAY.getFullYear() && month === TODAY.getMonth();
    const elapsed = isCurrentMonth ? TODAY.getDate() : totalDays;
    let doneDays = 0;
    let reps = 0;

    for (let day = 1; day <= totalDays; day += 1) {
      const rec = state.records[toKey(new Date(year, month, day, 12))];
      if (rec) {
        doneDays += 1;
        reps += Number(rec.reps) || 0;
      }
    }

    return {
      doneDays,
      reps,
      elapsed,
      totalDays,
      rate: Math.round((doneDays / Math.max(1, elapsed)) * 100),
    };
  }

  function getNextMilestone(streak, bestStreak) {
    const baseline = Math.max(streak, bestStreak);
    const next = MILESTONES.find((value) => value > baseline) || null;

    return {
      next,
      progress: next ? Math.min(1, streak / next) : 1,
    };
  }

  function getBadges(derived) {
    const { totals, bestStreak } = derived;

    return [
      {
        id: 'first',
        name: '初次撑起',
        desc: '完成第一次俯卧撑打卡',
        icon: 'spark',
        tone: 'lime',
        unlocked: totals.days >= 1,
        progress: Math.min(1, totals.days / 1),
        progressText:
          totals.days >= 1 ? `累计打卡 ${totals.days} 天` : '累计打卡 0 / 1 天',
      },
      {
        id: 'streak3',
        name: '火苗初燃',
        desc: '连续打卡 3 天',
        icon: 'flame',
        tone: 'orange',
        unlocked: bestStreak >= 3,
        progress: Math.min(1, bestStreak / 3),
        progressText:
          bestStreak >= 3
            ? `最佳连续 ${bestStreak} 天`
            : `最佳连续 ${bestStreak} / 3 天`,
      },
      {
        id: 'streak7',
        name: '一周不断',
        desc: '连续打卡 7 天',
        icon: 'calendar',
        tone: 'cream',
        unlocked: bestStreak >= 7,
        progress: Math.min(1, bestStreak / 7),
        progressText:
          bestStreak >= 7
            ? `最佳连续 ${bestStreak} 天`
            : `最佳连续 ${bestStreak} / 7 天`,
      },
      {
        id: 'total500',
        name: '五百次撑起',
        desc: '累计完成 500 个俯卧撑',
        icon: 'dumbbell',
        tone: 'lime',
        unlocked: totals.totalReps >= 500,
        progress: Math.min(1, totals.totalReps / 500),
        progressText:
          totals.totalReps >= 500
            ? `累计 ${formatNumber(totals.totalReps)} 个`
            : `累计 ${formatNumber(totals.totalReps)} / 500 个`,
      },
      {
        id: 'single50',
        name: '单日大力士',
        desc: '单日完成 50 个俯卧撑',
        icon: 'bolt',
        tone: 'orange',
        unlocked: totals.maxReps >= 50,
        progress: Math.min(1, totals.maxReps / 50),
        progressText:
          totals.maxReps >= 50
            ? `单日最高 ${totals.maxReps} 个`
            : `单日最高 ${totals.maxReps} / 50 个`,
      },
      {
        id: 'streak21',
        name: '习惯成形',
        desc: '连续打卡 21 天',
        icon: 'crown',
        tone: 'cream',
        unlocked: bestStreak >= 21,
        progress: Math.min(1, bestStreak / 21),
        progressText:
          bestStreak >= 21
            ? `最佳连续 ${bestStreak} 天`
            : `最佳连续 ${bestStreak} / 21 天`,
      },
    ];
  }

  // ---------------------------------------------------------------------------
  // DOM 引用
  // ---------------------------------------------------------------------------

  const appRoot = document.getElementById('app');
  const authRoot = document.getElementById('auth-root');
  const view = document.getElementById('view');
  const sheetRoot = document.getElementById('sheet-root');
  const toastRoot = document.getElementById('toast-root');
  const topbarStreak = document.getElementById('topbar-streak');
  const tabIndicator = document.getElementById('tab-indicator');
  const tabs = Array.from(document.querySelectorAll('.tab'));
  const confettiCanvas = document.getElementById('confetti');

  // ---------------------------------------------------------------------------
  // 页面渲染
  // ---------------------------------------------------------------------------

  function renderView({ animate = false } = {}) {
    const derived = getDerived();

    topbarStreak.textContent = String(derived.currentStreak);
    updateNav();
    document.title = PAGE_TITLES[state.tab] || PAGE_TITLES.today;

    let content;
    if (state.tab === 'history') content = renderHistory(derived);
    else if (state.tab === 'badges') content = renderBadges(derived);
    else content = renderToday(derived);

    view.innerHTML = `<div class="view-inner${animate ? ' is-entering' : ''}">${content}</div>`;

    if (state.tab === 'history') bindCalendarSwipe();
  }

  function updateNav() {
    for (const tab of tabs) {
      const active = tab.dataset.tab === state.tab;
      tab.classList.toggle('is-active', active);
      if (active) tab.setAttribute('aria-current', 'page');
      else tab.removeAttribute('aria-current');
    }

    tabIndicator.style.transform = `translateX(${TAB_ORDER.indexOf(state.tab) * 100}%)`;
  }

  function renderToday(derived) {
    const { currentStreak, bestStreak, todayRec, todayDone } = derived;
    const week = calcWeekData();
    const weekDone = week.filter((day) => day.done).length;
    const month = calcMonthStats(TODAY.getFullYear(), TODAY.getMonth());
    const greeting = getGreeting(new Date().getHours());
    const goal = state.goal;
    const minutes = Math.max(1, Math.round(goal / 10));
    const dateText = `${TODAY.getMonth() + 1}月${TODAY.getDate()}日 · ${DAY_NAMES[TODAY.getDay()]}`;

    return `
      <section class="home-head">
        <p class="eyebrow">${dateText}</p>
        <h1>${greeting}，撑友。</h1>
      </section>

      <section class="hero-card ${todayDone ? 'is-done' : ''}" aria-labelledby="hero-title">
        <span class="hero-watermark" aria-hidden="true">PUSH</span>
        <div class="hero-top">
          <span class="chip">
            <i class="chip-dot" aria-hidden="true"></i>
            ${todayDone ? '今日已打卡' : '今日挑战'}
          </span>
          <button class="goal-pill" type="button" data-action="open-goal" aria-label="调整每日目标，当前 ${goal} 个">
            每日目标 <b>${goal}</b> 个 ${icon('edit')}
          </button>
        </div>
        <div class="hero-main">
          <div class="hero-copy">
            <p class="hero-kicker">${todayDone ? 'DONE FOR TODAY' : 'NO EXCUSES'}</p>
            <h2 class="hero-title" id="hero-title">${
              todayDone ? '漂亮，<br>撑住了！' : '今天，<br>撑住了吗？'
            }</h2>
            <p class="hero-sub">${
              todayDone
                ? `已完成 ${todayRec.reps} 个 · 连续 ${currentStreak} 天`
                : `目标 ${goal} 个 · 约 ${minutes} 分钟`
            }</p>
          </div>
          <button class="check-btn ${todayDone ? 'is-done' : 'is-idle'}" type="button" data-action="hero-check" aria-label="${
            todayDone ? '今日已打卡，点击查看或修改记录' : '完成今日俯卧撑打卡'
          }">
            <svg class="ring" viewBox="0 0 120 120" aria-hidden="true">
              <circle class="ring-track" cx="60" cy="60" r="56" pathLength="100"></circle>
              <circle class="ring-progress" cx="60" cy="60" r="56" pathLength="100" style="stroke-dasharray:100;stroke-dashoffset:${
                todayDone ? 0 : 100
              }"></circle>
            </svg>
            <span class="check-core">
              ${icon(todayDone ? 'check' : 'arrow-up')}
              <span>${todayDone ? '已打卡' : '打卡'}</span>
            </span>
          </button>
        </div>
      </section>

      <section class="week-card" aria-labelledby="week-title">
        <div class="section-head">
          <div>
            <p class="eyebrow">THIS WEEK</p>
            <h2 id="week-title">本周节奏</h2>
          </div>
          <div class="week-score"><b>${weekDone}</b><span>/ 7 天</span></div>
        </div>
        <div class="week-row">
          ${week
            .map((day) => {
              const dateLabel = `${day.date.getMonth() + 1}月${day.date.getDate()}日 ${DAY_NAMES[day.date.getDay()]}`;
              return `
                <button
                  class="week-day ${day.done ? 'is-done' : ''} ${day.isToday ? 'is-today' : ''} ${day.isFuture ? 'is-future' : ''}"
                  type="button"
                  data-action="open-day"
                  data-date="${day.key}"
                  ${day.isFuture ? 'disabled' : ''}
                  aria-label="${dateLabel}，${day.done ? '已打卡' : '未打卡'}${day.isToday ? '，今天' : ''}"
                >
                  <span class="week-day-name">${day.label}</span>
                  <span class="week-day-circle">${
                    day.done ? icon('check') : day.isFuture ? '' : '<i aria-hidden="true"></i>'
                  }</span>
                  <span class="week-day-num">${day.isToday ? '今天' : day.date.getDate()}</span>
                </button>`;
            })
            .join('')}
        </div>
        <div class="week-bar" aria-hidden="true"><span style="width:${(weekDone / 7) * 100}%"></span></div>
      </section>

      <section class="quick-grid" aria-label="数据概览">
        <article class="stat-card">
          <div class="stat-top">
            <span class="stat-label">当前连续</span>
            <span class="stat-icon is-hot">${icon('flame')}</span>
          </div>
          <div class="stat-value"><b>${currentStreak}</b><span>天</span></div>
          <p class="stat-sub">最佳纪录 ${bestStreak} 天</p>
        </article>
        <article class="stat-card">
          <div class="stat-top">
            <span class="stat-label">本月完成</span>
            <span class="stat-icon">${icon('target')}</span>
          </div>
          <div class="stat-value"><b>${month.doneDays}</b><span>天</span></div>
          <p class="stat-sub">出勤率 ${month.rate}%</p>
          <div class="stat-mini-bar" aria-hidden="true"><span style="width:${Math.min(100, month.rate)}%"></span></div>
        </article>
      </section>

      <p class="home-quote">
        “撑不住的时候，先做 5 个。”
        <span>— 撑住语录 · VOL.01</span>
      </p>
    `;
  }

  function renderHistory(derived) {
    const year = state.calMonth.getFullYear();
    const month = state.calMonth.getMonth();
    const monthStats = calcMonthStats(year, month);
    const isCurrentMonth = year === TODAY.getFullYear() && month === TODAY.getMonth();
    const firstDay = new Date(year, month, 1, 12);
    const firstWeekday = (firstDay.getDay() + 6) % 7; // 周一 = 0
    const totalDays = monthStats.totalDays;
    const animClass = state.calAnim || '';
    state.calAnim = null;

    const cells = [];
    for (let i = 0; i < firstWeekday; i += 1) {
      cells.push('<span class="cal-empty" aria-hidden="true"></span>');
    }

    for (let day = 1; day <= totalDays; day += 1) {
      const date = new Date(year, month, day, 12);
      const key = toKey(date);
      const done = Boolean(state.records[key]);
      const isToday = key === TODAY_KEY;
      const isFuture = key > TODAY_KEY;
      const label = `${month + 1}月${day}日 ${DAY_NAMES[date.getDay()]}，${done ? '已打卡' : '未打卡'}${
        isToday ? '，今天' : ''
      }`;

      cells.push(`
        <button
          class="cal-day ${done ? 'is-done' : ''} ${isToday ? 'is-today' : ''} ${isFuture ? 'is-future' : ''}"
          type="button"
          data-action="open-day"
          data-date="${key}"
          ${isFuture ? 'disabled' : ''}
          aria-label="${label}"
        >${day}</button>`);
    }

    // 按周汇总当月节奏
    const weeks = [];
    for (let day = 1; day <= totalDays; day += 1) {
      const weekIndex = Math.floor((firstWeekday + day - 1) / 7);
      if (!weeks[weekIndex]) weeks[weekIndex] = { done: 0 };
      if (state.records[toKey(new Date(year, month, day, 12))]) {
        weeks[weekIndex].done += 1;
      }
    }

    const todayWeekIndex = isCurrentMonth
      ? Math.floor((firstWeekday + TODAY.getDate() - 1) / 7)
      : -1;

    return `
      <header class="page-head">
        <p class="eyebrow">HISTORY · 记录</p>
        <h1>每一次撑起，<br>都算数。</h1>
        <p class="page-sub">点选任意日期，补记或修改当天的打卡。左右滑动日历可以切换月份。</p>
      </header>

      <section class="calendar-card ${animClass}" aria-label="${year}年${month + 1}月打卡日历">
        <div class="cal-head">
          <button class="cal-nav" type="button" data-action="cal-prev" aria-label="上一个月">
            ${icon('chevron-left')}
          </button>
          <div class="cal-title-wrap">
            <p class="eyebrow">MONTHLY LOG</p>
            <h2 class="cal-title"><b>${year}</b> 年 ${month + 1} 月</h2>
          </div>
          <button class="cal-nav" type="button" data-action="cal-next" aria-label="下一个月" ${
            isCurrentMonth ? 'disabled' : ''
          }>
            ${icon('chevron-right')}
          </button>
        </div>

        <div class="cal-summary">
          <div class="cal-summary-item"><b>${monthStats.doneDays}<small>天</small></b><span>本月打卡</span></div>
          <div class="cal-summary-item"><b>${monthStats.rate}<small>%</small></b><span>出勤率</span></div>
          <div class="cal-summary-item"><b>${formatNumber(monthStats.reps)}</b><span>累计个数</span></div>
        </div>

        <div class="cal-weekdays" aria-hidden="true">
          ${DAY_SHORT.map((day) => `<span>${day}</span>`).join('')}
        </div>
        <div class="cal-grid">
          ${cells.join('')}
        </div>

        ${monthStats.doneDays === 0 ? '<p class="cal-empty-note">这个月还没有打卡记录，点一个日期开始补记吧。</p>' : ''}

        <div class="cal-legend">
          <span class="legend-item"><i class="legend-swatch done"></i>已打卡</span>
          <span class="legend-item"><i class="legend-swatch today"></i>今天</span>
          <span class="legend-item"><i class="legend-swatch plain"></i>未打卡</span>
        </div>
      </section>

      <section class="rhythm-card" aria-labelledby="rhythm-title">
        <div class="section-head">
          <div>
            <p class="eyebrow">MONTHLY RHYTHM</p>
            <h2 id="rhythm-title">本月节奏</h2>
          </div>
          <div class="week-score"><b>${weeks.length}</b><span>周</span></div>
        </div>
        <div class="rhythm-chart" role="img" aria-label="${month + 1}月每周打卡天数柱状图">
          ${weeks
            .map((week, index) => {
              const height = week.done === 0 ? 4 : Math.max(12, (week.done / 7) * 100);
              return `
                <div class="rhythm-col ${index === todayWeekIndex ? 'is-current' : ''}">
                  <span class="rhythm-val">${week.done}</span>
                  <div class="rhythm-track"><span class="rhythm-fill" style="height:${height}%"></span></div>
                  <span class="rhythm-label">第${index + 1}周</span>
                </div>`;
            })
            .join('')}
        </div>
      </section>
    `;
  }

  function renderBadges(derived) {
    const { currentStreak, bestStreak, totals } = derived;
    const badges = getBadges(derived);
    const unlockedCount = badges.filter((badge) => badge.unlocked).length;
    const milestone = getNextMilestone(currentStreak, bestStreak);

    return `
      <header class="page-head">
        <p class="eyebrow">ACHIEVEMENTS · 成就</p>
        <h1>撑出来的<br>每一枚勋章。</h1>
      </header>

      <section class="streak-card" aria-labelledby="streak-title">
        <div class="streak-card-top">
          <span class="streak-card-label" id="streak-title">CURRENT STREAK · 当前连续</span>
          <span class="streak-flame">${icon('flame')}</span>
        </div>
        <div class="streak-big"><b>${currentStreak}</b><span>天</span></div>
        <div class="streak-meta">
          <span>最佳纪录 ${bestStreak} 天</span>
          <span>累计打卡 ${totals.days} 天</span>
        </div>
        <div class="streak-goal">
          <div
            class="streak-goal-track"
            role="progressbar"
            aria-label="连续打卡目标进度"
            aria-valuemin="0"
            aria-valuemax="${milestone.next || 100}"
            aria-valuenow="${currentStreak}"
          >
            <span class="streak-goal-fill" style="width:${milestone.progress * 100}%"></span>
          </div>
          <div class="streak-goal-copy">
            <span>${
              milestone.next ? `下一个目标：连续 ${milestone.next} 天` : '已达成全部连续里程碑'
            }</span>
            <span>${milestone.next ? `${currentStreak} / ${milestone.next}` : 'MAX'}</span>
          </div>
        </div>
      </section>

      <div class="mini-totals" aria-label="累计数据">
        <div class="mini-total"><b>${totals.days}</b><span>累计打卡 / 天</span></div>
        <div class="mini-total"><b>${formatNumber(totals.totalReps)}</b><span>累计俯卧撑 / 个</span></div>
        <div class="mini-total"><b>${totals.avg}</b><span>日均 / 个</span></div>
      </div>

      <section class="mt-section" aria-labelledby="badge-wall-title">
        <div class="section-head">
          <div>
            <p class="eyebrow">BADGE WALL</p>
            <h2 id="badge-wall-title">勋章墙</h2>
          </div>
          <div class="badge-count"><b>${unlockedCount}</b><span>/ ${badges.length} 已解锁</span></div>
        </div>
        <div class="badge-grid">
          ${badges
            .map(
              (badge) => `
                <button
                  class="badge-card ${badge.unlocked ? '' : 'is-locked'}"
                  type="button"
                  data-action="badge"
                  data-badge="${badge.id}"
                  aria-label="${badge.name}，${badge.unlocked ? '已解锁' : '未解锁'}：${badge.desc}"
                >
                  <span class="badge-top">
                    <span class="badge-icon ${badge.tone}">${icon(badge.icon)}</span>
                    <span class="badge-state">${icon(badge.unlocked ? 'check' : 'lock')}</span>
                  </span>
                  <span class="badge-name">${badge.name}</span>
                  <span class="badge-desc">${badge.desc}</span>
                  <span class="badge-progress">
                    <span class="badge-progress-track" aria-hidden="true">
                      <span class="badge-progress-fill" style="width:${Math.round(badge.progress * 100)}%"></span>
                    </span>
                    <span class="badge-progress-copy">${badge.progressText}</span>
                  </span>
                </button>`
            )
            .join('')}
        </div>
      </section>
    `;
  }

  // ---------------------------------------------------------------------------
  // 月份切换与滑动
  // ---------------------------------------------------------------------------

  function changeMonth(delta) {
    const next = new Date(state.calMonth.getFullYear(), state.calMonth.getMonth() + delta, 1, 12);
    if (next > CURRENT_MONTH_START) return;

    state.calMonth = next;
    state.calAnim = delta > 0 ? 'cal-next' : 'cal-prev';
    renderView();
    haptic(6);

    const card = view.querySelector('.calendar-card');
    if (card) {
      const clear = () => card.classList.remove('cal-next', 'cal-prev');
      card.addEventListener('animationend', clear, { once: true });
      window.setTimeout(clear, 420);
    }
  }

  function bindCalendarSwipe() {
    const card = view.querySelector('.calendar-card');
    if (!card) return;

    let startX = 0;
    let startY = 0;
    let tracking = false;

    card.addEventListener(
      'touchstart',
      (event) => {
        if (event.touches.length !== 1) return;
        tracking = true;
        startX = event.touches[0].clientX;
        startY = event.touches[0].clientY;
      },
      { passive: true }
    );

    card.addEventListener(
      'touchend',
      (event) => {
        if (!tracking) return;
        tracking = false;

        const touch = event.changedTouches[0];
        const deltaX = touch.clientX - startX;
        const deltaY = touch.clientY - startY;

        if (Math.abs(deltaX) < 50 || Math.abs(deltaX) < Math.abs(deltaY) * 1.4) return;
        changeMonth(deltaX < 0 ? 1 : -1);
      },
      { passive: true }
    );

    card.addEventListener('touchcancel', () => {
      tracking = false;
    }, { passive: true });
  }

  // ---------------------------------------------------------------------------
  // 底部弹层
  // ---------------------------------------------------------------------------

  let sheetTimer = null;

  function openDaySheet(key) {
    if (!key || key > TODAY_KEY) return;

    const rec = state.records[key] || null;
    state.lastFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    state.sheet = {
      type: 'day',
      key,
      date: fromKey(key),
      isToday: key === TODAY_KEY,
      wasDone: Boolean(rec),
      done: Boolean(rec),
      reps: rec ? Number(rec.reps) : state.goal,
    };
    mountSheet();
  }

  function openGoalSheet() {
    state.lastFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    state.sheet = { type: 'goal', value: state.goal };
    mountSheet();
  }

  function mountSheet() {
    if (!state.sheet) return;

    clearToast();
    clearTimeout(sheetTimer);
    sheetRoot.innerHTML =
      state.sheet.type === 'day' ? renderDaySheetShell() : renderGoalSheetShell();
    document.body.classList.add('no-scroll');
    appRoot.inert = true;

    const closeButton = sheetRoot.querySelector('.sheet-close');
    if (closeButton) closeButton.focus({ preventScroll: true });
  }

  function closeSheet() {
    if (!state.sheet) return;

    state.sheet = null;
    const backdrop = sheetRoot.querySelector('.sheet-backdrop');

    if (!backdrop) {
      finishSheetClose();
      return;
    }

    backdrop.classList.add('is-closing');
    clearTimeout(sheetTimer);
    sheetTimer = window.setTimeout(finishSheetClose, reduceMotion ? 0 : 220);
  }

  function finishSheetClose() {
    if (state.sheet) return;

    sheetRoot.innerHTML = '';
    document.body.classList.remove('no-scroll');
    appRoot.inert = false;

    if (state.lastFocus && document.contains(state.lastFocus)) {
      try {
        state.lastFocus.focus({ preventScroll: true });
      } catch {
        /* 忽略无法聚焦的情况 */
      }
    }
    state.lastFocus = null;
  }

  function updateSheetContent(focusSelector) {
    const container = sheetRoot.querySelector('#sheet-content');
    if (!container || !state.sheet) return;

    container.innerHTML =
      state.sheet.type === 'day' ? renderDaySheetContent() : renderGoalSheetContent();

    if (focusSelector) {
      const target = container.querySelector(focusSelector);
      if (target) target.focus({ preventScroll: true });
    }
  }

  function renderDaySheetShell() {
    const date = state.sheet.date;
    const title = `${date.getMonth() + 1}月${date.getDate()}日 · ${DAY_NAMES[date.getDay()]}`;

    return `
      <div class="sheet-backdrop">
        <section class="sheet" role="dialog" aria-modal="true" aria-labelledby="sheet-title">
          <div class="sheet-grabber" aria-hidden="true"></div>
          <div class="sheet-head">
            <div>
              <h2 id="sheet-title">${title}</h2>
              <p>${state.sheet.isToday ? '今天的俯卧撑，撑住了吗？' : '补记或修改这一天的打卡。'}</p>
            </div>
            <button class="sheet-close" type="button" data-action="sheet-close" aria-label="关闭">
              ${icon('close')}
            </button>
          </div>
          <div id="sheet-content">${renderDaySheetContent()}</div>
        </section>
      </div>
    `;
  }

  function renderDaySheetContent() {
    const sheet = state.sheet;
    if (!sheet || sheet.type !== 'day') return '';

    const reps = clampReps(sheet.reps);
    const presets = [20, 30, 40, 50];
    const saveLabel = sheet.done ? '保存记录' : sheet.wasDone ? '取消打卡' : '保存';
    const statusTitle = sheet.done
      ? sheet.isToday
        ? '今天撑住了'
        : '这天撑住了'
      : sheet.isToday
        ? '还没打卡'
        : '这天没有打卡';
    const statusSub = sheet.done
      ? `已完成 ${reps} 个俯卧撑`
      : '做了就点亮它，哪怕只做了几个。';

    return `
      <div class="sheet-status ${sheet.done ? 'is-done' : ''}">
        <span class="sheet-status-icon">${icon(sheet.done ? 'check' : 'arrow-up')}</span>
        <div>
          <strong>${statusTitle}</strong>
          <span>${statusSub}</span>
        </div>
      </div>

      <button
        class="toggle-row"
        type="button"
        role="switch"
        aria-checked="${sheet.done}"
        data-action="draft-toggle"
      >
        <span>
          <strong>已完成俯卧撑</strong>
          <small>打开后可以调整完成的个数</small>
        </span>
        <span class="switch${sheet.done ? ' is-on' : ''}" aria-hidden="true"></span>
      </button>

      ${
        sheet.done
          ? `
        <div class="reps-box">
          <div class="reps-box-head">
            <strong>完成个数</strong>
            <span>按实际数量调整</span>
          </div>
          <div class="reps-stepper">
            <button class="step-btn" type="button" data-action="draft-step" data-step="-5" aria-label="减少 5 个">
              ${icon('minus')}
            </button>
            <div class="reps-value" aria-live="polite"><b>${reps}</b><span>个</span></div>
            <button class="step-btn" type="button" data-action="draft-step" data-step="5" aria-label="增加 5 个">
              ${icon('plus')}
            </button>
          </div>
          <div class="reps-presets" role="group" aria-label="快捷选择个数">
            ${presets
              .map(
                (preset) => `
                  <button
                    class="reps-preset ${reps === preset ? 'is-active' : ''}"
                    type="button"
                    data-action="draft-preset"
                    data-reps="${preset}"
                    aria-pressed="${reps === preset}"
                  >${preset}</button>`
              )
              .join('')}
          </div>
        </div>`
          : ''
      }

      <div class="sheet-actions">
        <button class="btn btn-ghost" type="button" data-action="sheet-close">取消</button>
        <button class="btn btn-primary" type="button" data-action="save-day">${saveLabel}</button>
      </div>
    `;
  }

  function renderGoalSheetShell() {
    return `
      <div class="sheet-backdrop">
        <section class="sheet" role="dialog" aria-modal="true" aria-labelledby="sheet-title">
          <div class="sheet-grabber" aria-hidden="true"></div>
          <div class="sheet-head">
            <div>
              <h2 id="sheet-title">每日目标</h2>
              <p>定一个够得着、又有点挑战的数字。</p>
            </div>
            <button class="sheet-close" type="button" data-action="sheet-close" aria-label="关闭">
              ${icon('close')}
            </button>
          </div>
          <div id="sheet-content">${renderGoalSheetContent()}</div>
        </section>
      </div>
    `;
  }

  function renderGoalSheetContent() {
    const sheet = state.sheet;
    if (!sheet || sheet.type !== 'goal') return '';

    const value = clampGoal(sheet.value);
    const presets = [20, 30, 40, 50];
    const minutes = Math.max(1, Math.round(value / 10));
    const sets = Math.max(1, Math.ceil(value / 10));

    return `
      <div class="goal-display">
        <div class="goal-number" aria-live="polite"><b>${value}</b><span>个 / 天</span></div>
        <div class="goal-stepper">
          <button class="step-btn" type="button" data-action="goal-step" data-step="-5" aria-label="减少 5 个目标">
            ${icon('minus')}
          </button>
          <span class="goal-stepper-label">调整目标</span>
          <button class="step-btn" type="button" data-action="goal-step" data-step="5" aria-label="增加 5 个目标">
            ${icon('plus')}
          </button>
        </div>
      </div>

      <div class="goal-presets" role="group" aria-label="快捷目标">
        ${presets
          .map(
            (preset) => `
              <button
                class="reps-preset ${value === preset ? 'is-active' : ''}"
                type="button"
                data-action="goal-preset"
                data-reps="${preset}"
                aria-pressed="${value === preset}"
              >${preset} 个</button>`
          )
          .join('')}
      </div>
      <p class="goal-hint">约 ${minutes} 分钟 · 建议拆成 ${sets} 组完成，轻松一点才能撑得更久。</p>

      <div class="sheet-actions">
        <button class="btn btn-ghost" type="button" data-action="sheet-close">取消</button>
        <button class="btn btn-primary" type="button" data-action="save-goal">设为 ${value} 个</button>
      </div>
    `;
  }

  function saveDaySheet() {
    const sheet = state.sheet;
    if (!sheet || sheet.type !== 'day') return;

    const day = sheet.key;
    const dateLabel = `${sheet.date.getMonth() + 1}月${sheet.date.getDate()}日`;
    const previous = state.records[day] ? { ...state.records[day] } : null;
    const nextDone = Boolean(sheet.done);
    const nextReps = clampReps(sheet.reps);
    const nextRecord = nextDone ? { reps: nextReps } : null;
    const changed = !sameRecord(previous, nextRecord);
    const newlyCheckedToday = sheet.isToday && nextDone && !previous;

    if (changed) {
      if (nextRecord) state.records[day] = { reps: nextReps, version: previous?.version ?? null };
      else delete state.records[day];

      const seq = ++state.mutationSeq;
      const expectedVersion = previous ? previous.version : null;
      const request = nextRecord
        ? PushupApi.putRecord(day, nextReps, expectedVersion)
        : PushupApi.deleteRecord(day, expectedVersion);

      request
        .then((snap) => {
          if (seq === state.mutationSeq) {
            applySnapshot(snap);
            renderView();
          }
        })
        .catch((err) => {
          if (err.status === 401) {
            showAuth('登录已过期，请重新登录');
            return;
          }
          if (err.status === 409) {
            refreshSnapshot();
            showToast('记录已在其他设备更新，已刷新数据', { duration: 2600 });
            return;
          }
          if (previous) state.records[day] = previous;
          else delete state.records[day];
          renderView();
          showToast(`保存失败：${friendlyError(err)}`, { duration: 3200 });
        });
    }

    renderView();

    if (changed) {
      let focusTarget;
      if (sheet.isToday && state.tab === 'today') {
        focusTarget = view.querySelector('[data-action="hero-check"]');
      } else {
        focusTarget =
          view.querySelector(`[data-action="open-day"][data-date="${day}"]`) ||
          view.querySelector('[data-action="hero-check"]');
      }
      if (focusTarget) state.lastFocus = focusTarget;
    }

    closeSheet();

    if (!changed) return;

    haptic(newlyCheckedToday ? 18 : 10);

    if (newlyCheckedToday) celebrateFromHero();

    const message = nextDone
      ? `${sheet.isToday ? '今日' : dateLabel}打卡已保存 · ${nextReps} 个`
      : `${sheet.isToday ? '今日' : dateLabel}已取消打卡`;

    showToast(message, {
      actionLabel: '撤销',
      duration: 3800,
      onAction: () => {
        const current = state.records[day] || null;
        const currentVersion = current && current.version != null ? current.version : undefined;

        if (previous) state.records[day] = { reps: previous.reps, version: currentVersion ?? previous.version ?? null };
        else delete state.records[day];
        renderView();

        const seq = ++state.mutationSeq;
        const request = previous
          ? PushupApi.putRecord(day, previous.reps, current ? currentVersion ?? null : null)
          : PushupApi.deleteRecord(day, currentVersion);

        request
          .then((snap) => {
            if (seq === state.mutationSeq) {
              applySnapshot(snap);
              renderView();
            }
            showToast('已撤销本次修改', { duration: 1800 });
          })
          .catch((err) => {
            if (err.status === 401) {
              showAuth('登录已过期，请重新登录');
              return;
            }
            refreshSnapshot();
            showToast(`撤销失败：${friendlyError(err)}`, { duration: 2600 });
          });
      },
    });
  }

  function saveGoalSheet() {
    const sheet = state.sheet;
    if (!sheet || sheet.type !== 'goal') return;

    const nextGoal = clampGoal(sheet.value);
    const previousGoal = state.goal;
    state.goal = nextGoal;
    const seq = ++state.mutationSeq;

    renderView();
    closeSheet();
    haptic(10);

    PushupApi.updateSettings(nextGoal)
      .then((snap) => {
        if (seq === state.mutationSeq) {
          applySnapshot(snap);
          renderView();
        }
      })
      .catch((err) => {
        if (err.status === 401) {
          showAuth('登录已过期，请重新登录');
          return;
        }
        state.goal = previousGoal;
        renderView();
        showToast(`目标设置失败：${friendlyError(err)}`, { duration: 3200 });
      });

    showToast(`每日目标已设为 ${nextGoal} 个`, { duration: 2600 });
  }

  function sameRecord(a, b) {
    if (!a && !b) return true;
    if (!a || !b) return false;
    return Number(a.reps) === Number(b.reps);
  }

  // ---------------------------------------------------------------------------
  // 主交互
  // ---------------------------------------------------------------------------

  function handleHeroCheck() {
    // 已打卡时，按钮变成查看 / 修改入口
    if (state.records[TODAY_KEY]) {
      openDaySheet(TODAY_KEY);
      return;
    }

    const day = TODAY_KEY;
    const reps = state.goal;
    state.records[day] = { reps, version: null };
    const seq = ++state.mutationSeq;

    haptic(18);
    renderView();
    celebrateFromHero();

    PushupApi.putRecord(day, reps, null)
      .then((snap) => {
        if (seq === state.mutationSeq) {
          applySnapshot(snap);
          renderView();
        }
      })
      .catch((err) => {
        if (err.status === 401) {
          showAuth('登录已过期，请重新登录');
          return;
        }
        if (err.status === 409) {
          refreshSnapshot();
          showToast('记录已在其他设备更新，已刷新数据', { duration: 2600 });
          return;
        }
        delete state.records[day];
        renderView();
        showToast(`打卡失败：${friendlyError(err)}`, { duration: 3200 });
      });

    showToast('打卡成功，今天又撑住了！', {
      actionLabel: '撤销',
      duration: 4200,
      onAction: () => {
        const current = state.records[day];
        const version = current && current.version != null ? current.version : undefined;
        delete state.records[day];
        const seq2 = ++state.mutationSeq;
        renderView();

        PushupApi.deleteRecord(day, version)
          .then((snap) => {
            if (seq2 === state.mutationSeq) {
              applySnapshot(snap);
              renderView();
            }
            showToast('已撤销今日打卡', { duration: 1800 });
          })
          .catch((err) => {
            if (err.status === 401) {
              showAuth('登录已过期，请重新登录');
              return;
            }
            refreshSnapshot();
            showToast(`撤销失败：${friendlyError(err)}`, { duration: 2600 });
          });
      },
    });
  }

  function handleBadgeClick(element) {
    const badge = getBadges(getDerived()).find((item) => item.id === element.dataset.badge);
    if (!badge) return;

    if (badge.unlocked) {
      haptic(12);
      if (!reduceMotion && typeof element.animate === 'function') {
        element.animate(
          [
            { transform: 'translateY(0) scale(1) rotate(0deg)' },
            { transform: 'translateY(-4px) scale(1.035) rotate(-1.2deg)' },
            { transform: 'translateY(0) scale(1) rotate(0deg)' },
          ],
          { duration: 420, easing: 'cubic-bezier(0.3, 1.3, 0.5, 1)' }
        );
      }
      showToast(`「${badge.name}」已解锁 · ${badge.desc}`, { duration: 2600 });
    } else {
      haptic(6);
      showToast(`「${badge.name}」还差一点：${badge.progressText}`, { duration: 3000 });
    }
  }

  function setTab(tab) {
    if (!TAB_ORDER.includes(tab)) return;

    const changed = tab !== state.tab;
    if (state.sheet) closeSheet();
    clearToast();

    state.tab = tab;
    state.calAnim = null;
    renderView({ animate: changed });

    try {
      window.scrollTo({ top: 0, behavior: reduceMotion ? 'auto' : 'smooth' });
    } catch {
      window.scrollTo(0, 0);
    }

    if (changed) haptic(6);
  }

  // ---------------------------------------------------------------------------
  // 轻提示
  // ---------------------------------------------------------------------------

  let toastTimer = null;

  function clearToast() {
    if (toastTimer) {
      clearTimeout(toastTimer);
      toastTimer = null;
    }
    toastRoot.innerHTML = '';
  }

  function showToast(message, { actionLabel = '', onAction = null, duration = 2800 } = {}) {
    clearToast();

    const toast = document.createElement('div');
    toast.className = `toast${actionLabel ? '' : ' no-action'}`;

    const text = document.createElement('span');
    text.className = 'toast-message';
    text.textContent = message;
    toast.appendChild(text);

    if (actionLabel) {
      const actionButton = document.createElement('button');
      actionButton.type = 'button';
      actionButton.className = 'toast-action';
      actionButton.textContent = actionLabel;
      actionButton.addEventListener('click', () => {
        clearToast();
        if (typeof onAction === 'function') onAction();
      });
      toast.appendChild(actionButton);
    }

    toastRoot.appendChild(toast);

    toastTimer = window.setTimeout(() => {
      toast.classList.add('is-leaving');
      toastTimer = window.setTimeout(
        () => {
          toastRoot.innerHTML = '';
          toastTimer = null;
        },
        reduceMotion ? 0 : 190
      );
    }, duration);
  }

  // ---------------------------------------------------------------------------
  // 礼花
  // ---------------------------------------------------------------------------

  const confettiCtx = confettiCanvas.getContext('2d');
  let confettiParticles = [];
  let confettiRaf = null;
  let confettiLastTime = 0;

  function resizeConfettiCanvas() {
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    confettiCanvas.width = Math.floor(window.innerWidth * dpr);
    confettiCanvas.height = Math.floor(window.innerHeight * dpr);
    confettiCtx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }

  function celebrateFromHero() {
    if (reduceMotion) return;

    const button = view.querySelector('[data-action="hero-check"]');
    if (!button) return;

    const rect = button.getBoundingClientRect();
    burstConfetti(rect.left + rect.width / 2, rect.top + rect.height / 2, 96);
  }

  function burstConfetti(x, y, count = 90) {
    if (reduceMotion) return;

    resizeConfettiCanvas();

    for (let i = 0; i < count; i += 1) {
      const angle = Math.random() * Math.PI * 2;
      const speed = 4 + Math.random() * 9;

      confettiParticles.push({
        x,
        y,
        vx: Math.cos(angle) * speed + (Math.random() - 0.5) * 2,
        vy: Math.sin(angle) * speed - 5.5 - Math.random() * 2.5,
        size: 5 + Math.random() * 7,
        color: CONFETTI_COLORS[Math.floor(Math.random() * CONFETTI_COLORS.length)],
        rotation: Math.random() * Math.PI * 2,
        spin: (Math.random() - 0.5) * 0.35,
        life: 1,
        decay: 0.01 + Math.random() * 0.008,
        shape: Math.random() > 0.32 ? 'rect' : 'circle',
        wobble: Math.random() * Math.PI * 2,
      });
    }

    if (!confettiRaf) {
      confettiLastTime = performance.now();
      confettiRaf = requestAnimationFrame(tickConfetti);
    }
  }

  function tickConfetti(now) {
    const delta = Math.min(32, now - confettiLastTime) || 16;
    confettiLastTime = now;
    const step = delta / 16.667;

    confettiCtx.clearRect(0, 0, window.innerWidth, window.innerHeight);
    confettiParticles = confettiParticles.filter((particle) => particle.life > 0);

    for (const particle of confettiParticles) {
      particle.vy += 0.32 * step;
      particle.vx *= Math.pow(0.985, step);
      particle.x += particle.vx * step;
      particle.y += particle.vy * step;
      particle.rotation += particle.spin * step;
      particle.wobble += 0.1 * step;
      particle.life -= particle.decay * step;

      const alpha = Math.max(0, Math.min(1, particle.life * 1.25));

      confettiCtx.save();
      confettiCtx.globalAlpha = alpha;
      confettiCtx.translate(particle.x + Math.sin(particle.wobble) * 1.2, particle.y);
      confettiCtx.rotate(particle.rotation);
      confettiCtx.fillStyle = particle.color;

      if (particle.shape === 'rect') {
        confettiCtx.fillRect(-particle.size / 2, -particle.size / 4, particle.size, particle.size / 2);
      } else {
        confettiCtx.beginPath();
        confettiCtx.arc(0, 0, particle.size / 2.6, 0, Math.PI * 2);
        confettiCtx.fill();
      }

      confettiCtx.restore();
    }

    if (confettiParticles.length > 0) {
      confettiRaf = requestAnimationFrame(tickConfetti);
    } else {
      confettiRaf = null;
      confettiCtx.clearRect(0, 0, window.innerWidth, window.innerHeight);
    }
  }

  // ---------------------------------------------------------------------------
  // 事件绑定
  // ---------------------------------------------------------------------------

  document.addEventListener('click', (event) => {
    const gotoElement = event.target.closest('[data-goto]');
    if (gotoElement) {
      setTab(gotoElement.dataset.goto);
      return;
    }

    if (event.target.classList && event.target.classList.contains('sheet-backdrop')) {
      closeSheet();
      return;
    }

    const trigger = event.target.closest('[data-action]');
    if (!trigger) return;

    const action = trigger.dataset.action;

    if (action === 'logout') {
      handleLogout();
      return;
    }
    if (action === 'hero-check') {
      handleHeroCheck();
      return;
    }
    if (action === 'open-goal') {
      openGoalSheet();
      return;
    }
    if (action === 'open-day') {
      openDaySheet(trigger.dataset.date);
      return;
    }
    if (action === 'badge') {
      handleBadgeClick(trigger);
      return;
    }
    if (action === 'cal-prev') {
      changeMonth(-1);
      return;
    }
    if (action === 'cal-next') {
      changeMonth(1);
      return;
    }
    if (action === 'sheet-close') {
      closeSheet();
      return;
    }

    const sheet = state.sheet;
    if (!sheet) return;

    switch (action) {
      case 'draft-toggle': {
        if (sheet.type !== 'day') return;
        sheet.done = !sheet.done;
        sheet.reps = clampReps(sheet.reps);
        haptic(7);
        updateSheetContent('[data-action="draft-toggle"]');
        break;
      }
      case 'draft-step': {
        if (sheet.type !== 'day') return;
        const step = Number(trigger.dataset.step) || 0;
        sheet.reps = clampReps(sheet.reps + step);
        haptic(5);
        updateSheetContent(`[data-action="draft-step"][data-step="${trigger.dataset.step}"]`);
        break;
      }
      case 'draft-preset': {
        if (sheet.type !== 'day') return;
        sheet.done = true;
        sheet.reps = clampReps(Number(trigger.dataset.reps));
        haptic(6);
        updateSheetContent(`[data-action="draft-preset"][data-reps="${trigger.dataset.reps}"]`);
        break;
      }
      case 'save-day': {
        saveDaySheet();
        break;
      }
      case 'goal-step': {
        if (sheet.type !== 'goal') return;
        const step = Number(trigger.dataset.step) || 0;
        sheet.value = clampGoal(sheet.value + step);
        haptic(5);
        updateSheetContent(`[data-action="goal-step"][data-step="${trigger.dataset.step}"]`);
        break;
      }
      case 'goal-preset': {
        if (sheet.type !== 'goal') return;
        sheet.value = clampGoal(Number(trigger.dataset.reps));
        haptic(6);
        updateSheetContent(`[data-action="goal-preset"][data-reps="${trigger.dataset.reps}"]`);
        break;
      }
      case 'save-goal': {
        saveGoalSheet();
        break;
      }
      default:
        break;
    }
  });

  document.addEventListener('keydown', (event) => {
    if (!state.sheet) return;

    if (event.key === 'Escape') {
      event.preventDefault();
      closeSheet();
      return;
    }

    if (event.key !== 'Tab') return;

    const focusable = Array.from(
      sheetRoot.querySelectorAll(
        'button:not(:disabled), [href], input:not(:disabled), [tabindex]:not([tabindex="-1"])'
      )
    ).filter((element) => element.offsetParent !== null);

    if (focusable.length === 0) return;

    const first = focusable[0];
    const last = focusable[focusable.length - 1];

    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  });

  window.addEventListener('resize', () => {
    if (confettiParticles.length > 0) resizeConfettiCanvas();
  });

  // ---------------------------------------------------------------------------
  // 快照、认证与启动
  // ---------------------------------------------------------------------------

  function friendlyError(err) {
    if (!err) return '未知错误';
    if (err.status === 0) return '网络连接失败';
    return err.message || '请求失败';
  }

  function applySnapshot(snap) {
    if (!snap) return;
    if (snap.today) {
      TODAY = fromKey(snap.today);
      TODAY_KEY = snap.today;
      CURRENT_MONTH_START = new Date(TODAY.getFullYear(), TODAY.getMonth(), 1, 12);
    }
    if (snap.settings && typeof snap.settings.dailyGoal === 'number') {
      state.goal = clampGoal(snap.settings.dailyGoal);
    }
    if (snap.records) {
      const next = {};
      for (const [key, rec] of Object.entries(snap.records)) {
        next[key] = {
          reps: Number(rec.reps) || 0,
          version: rec.version ?? null,
          updatedAt: rec.updatedAt ?? 0,
        };
      }
      state.records = next;
    }
    if (snap.user) state.user = snap.user;
    if (!state.calMonth || state.calMonth > CURRENT_MONTH_START) {
      state.calMonth = new Date(CURRENT_MONTH_START);
    }
  }

  async function refreshSnapshot() {
    try {
      const snap = await PushupApi.snapshot();
      applySnapshot(snap);
      renderView();
    } catch (err) {
      if (err.status === 401) {
        showAuth('登录已过期，请重新登录');
        return;
      }
      showToast(`刷新失败：${friendlyError(err)}`, { duration: 3000 });
    }
  }

  function renderAuth(message = '') {
    authRoot.hidden = false;
    authRoot.innerHTML = `
      <section class="auth-screen" aria-labelledby="auth-title">
        <div class="auth-card">
          <span class="brand-mark auth-mark" aria-hidden="true">撑</span>
          <p class="eyebrow">PUSH-UP CLUB</p>
          <h1 id="auth-title">撑住，<br>先登录。</h1>
          <p class="auth-sub">每天一点小坚持，记录稳稳存进你的加密数据库。</p>
          <form class="auth-form" id="login-form" novalidate>
            <label class="auth-field">
              <span>用户名</span>
              <input id="login-username" name="username" autocomplete="username" autocapitalize="none" spellcheck="false" maxlength="32" required />
            </label>
            <label class="auth-field">
              <span>密码</span>
              <input id="login-password" name="password" type="password" autocomplete="current-password" maxlength="128" required />
            </label>
            <p class="auth-error" id="login-error" role="alert" ${message ? '' : 'hidden'}>${escapeHtml(message)}</p>
            <button class="btn btn-primary auth-submit" type="submit">进入撑住</button>
          </form>
        </div>
      </section>`;

    const form = authRoot.querySelector('#login-form');
    const errorNode = authRoot.querySelector('#login-error');
    const submit = form.querySelector('.auth-submit');

    form.addEventListener('submit', async (event) => {
      event.preventDefault();
      const username = form.username.value.trim();
      const password = form.password.value;
      if (!username || !password) {
        errorNode.textContent = '请输入用户名和密码';
        errorNode.hidden = false;
        return;
      }
      errorNode.hidden = true;
      submit.disabled = true;
      submit.textContent = '正在登录…';
      try {
        await PushupApi.login(username, password);
        const snap = await PushupApi.snapshot();
        authRoot.hidden = true;
        authRoot.innerHTML = '';
        appRoot.hidden = false;
        applySnapshot(snap);
        state.tab = 'today';
        state.calMonth = new Date(CURRENT_MONTH_START);
        state.sheet = null;
        renderView({ animate: true });
      } catch (err) {
        errorNode.textContent =
          err.status === 0 ? '无法连接服务器，请稍后重试' : friendlyError(err);
        errorNode.hidden = false;
        submit.disabled = false;
        submit.textContent = '进入撑住';
      }
    });

    const firstInput = form.querySelector('#login-username');
    if (firstInput) firstInput.focus({ preventScroll: true });
  }

  function escapeHtml(value) {
    return String(value)
      .replaceAll('&', '&amp;')
      .replaceAll('<', '&lt;')
      .replaceAll('>', '&gt;')
      .replaceAll('"', '&quot;')
      .replaceAll("'", '&#39;');
  }

  function renderBootError(message) {
    authRoot.hidden = false;
    authRoot.innerHTML = `
      <section class="auth-screen">
        <div class="auth-card">
          <span class="brand-mark auth-mark" aria-hidden="true">撑</span>
          <p class="eyebrow">PUSH-UP CLUB</p>
          <h1>暂时连不上。</h1>
          <p class="auth-sub">${escapeHtml(message)}</p>
          <button class="btn btn-primary auth-submit" type="button" id="boot-retry">重新加载</button>
        </div>
      </section>`;
    const retry = authRoot.querySelector('#boot-retry');
    if (retry) retry.addEventListener('click', boot);
  }

  function showAuth(message = '') {
    if (state.sheet) closeSheet();
    clearToast();
    appRoot.hidden = true;
    authRoot.hidden = false;
    state.records = {};
    state.user = null;
    renderAuth(message);
  }

  async function handleLogout() {
    try {
      await PushupApi.logout();
    } catch {
      /* 忽略退出请求错误，本地仍然回到登录页 */
    }
    showAuth();
    showAuthToast('已退出登录');
  }

  function showAuthToast(message) {
    toastRoot.innerHTML = '';
    const toast = document.createElement('div');
    toast.className = 'toast no-action';
    const text = document.createElement('span');
    text.className = 'toast-message';
    text.textContent = message;
    toast.appendChild(text);
    toastRoot.appendChild(toast);
    window.setTimeout(() => {
      toast.classList.add('is-leaving');
      window.setTimeout(() => {
        if (toast.parentNode === toastRoot) toastRoot.innerHTML = '';
      }, 220);
    }, 1800);
  }

  async function boot() {
    authRoot.hidden = false;
    authRoot.innerHTML = `
      <section class="auth-screen">
        <div class="auth-card auth-loading">
          <span class="brand-mark auth-mark" aria-hidden="true">撑</span>
          <p class="eyebrow">PUSH-UP CLUB</p>
          <h1>正在撑住…</h1>
          <p class="auth-sub">正在连接你的打卡数据。</p>
        </div>
      </section>`;

    try {
      await PushupApi.me();
    } catch (err) {
      if (err.status === 401) {
        renderAuth();
        return;
      }
      renderBootError(err.status === 0 ? '网络连接失败，请确认服务已启动。' : friendlyError(err));
      return;
    }

    try {
      const snap = await PushupApi.snapshot();
      authRoot.hidden = true;
      authRoot.innerHTML = '';
      appRoot.hidden = false;
      applySnapshot(snap);
      state.calMonth = new Date(CURRENT_MONTH_START);
      renderView({ animate: true });
    } catch (err) {
      if (err.status === 401) {
        renderAuth('登录已过期，请重新登录');
        return;
      }
      renderBootError(friendlyError(err));
    }
  }

  // ---------------------------------------------------------------------------
  // 启动
  // ---------------------------------------------------------------------------

  boot();
})();
