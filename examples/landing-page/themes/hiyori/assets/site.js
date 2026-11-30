// Hiyori LP のスクリプト。公開ページの CSP（script-src 'self'）で動くように、テーマのファイルとして読み込む
// （base.html の script 要素。インラインのスクリプトや onclick 属性は使わない）。
// どれも、動かなくても内容は読める作りにしている（数字は最終の値、料金は月払い、要素は最初から表示）。
(function () {
  'use strict';

  var doc = document.documentElement;
  var reduceMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  // ------------------------------------------------------------ ヘッダー・ページの先頭へ
  var header = document.querySelector('[data-site-header]');
  var toTop = document.querySelector('[data-to-top]');
  function onScroll() {
    var y = window.scrollY;
    if (header) header.classList.toggle('is-scrolled', y > 8);
    if (toTop) toTop.classList.toggle('is-visible', y > 600);
  }
  window.addEventListener('scroll', onScroll, { passive: true });
  onScroll();

  // ------------------------------------------------------------ スマホのメニュー
  // 開閉はチェックボックス（CSS だけで動く）。ここでは、リンクを押したときと Esc で閉じる
  var navToggle = document.getElementById('site-nav-toggle');
  var nav = document.querySelector('[data-site-nav]');
  if (navToggle && nav) {
    nav.addEventListener('click', function (e) {
      if (e.target.closest('a')) navToggle.checked = false;
    });
    document.addEventListener('keydown', function (e) {
      if (e.key === 'Escape') navToggle.checked = false;
    });
  }

  // ------------------------------------------------------------ 表示中のセクションのメニューに印を付ける
  var navLinks = nav ? Array.prototype.slice.call(nav.querySelectorAll('a[href*="/#"]')) : [];
  var sections = navLinks
    .map(function (a) {
      var id = a.getAttribute('href').split('#')[1];
      return id ? document.getElementById(id) : null;
    })
    .filter(Boolean);
  if ('IntersectionObserver' in window && sections.length) {
    var current = new IntersectionObserver(
      function (entries) {
        entries.forEach(function (entry) {
          if (!entry.isIntersecting) return;
          navLinks.forEach(function (a) {
            a.classList.toggle('is-current', a.getAttribute('href').split('#')[1] === entry.target.id);
          });
        });
      },
      { rootMargin: '-45% 0px -50% 0px' },
    );
    sections.forEach(function (s) {
      current.observe(s);
    });
  }

  // ------------------------------------------------------------ スクロールで現れる
  // 最初の画面に見えている要素には付けない（読み込んだ直後にちらつかないように）
  var revealables = Array.prototype.slice.call(document.querySelectorAll('[data-reveal]'));
  if ('IntersectionObserver' in window && !reduceMotion && revealables.length) {
    var below = revealables.filter(function (el) {
      return el.getBoundingClientRect().top > window.innerHeight * 0.9;
    });
    // 同じ並びの要素は、少しずつ遅らせて出す
    below.forEach(function (el) {
      var siblings = Array.prototype.filter.call(el.parentElement.children, function (c) {
        return c.hasAttribute('data-reveal');
      });
      var index = siblings.indexOf(el);
      if (index > 0 && index < 4) el.classList.add('lp-reveal-d' + index);
    });
    doc.classList.add('is-ready');
    revealables.forEach(function (el) {
      if (below.indexOf(el) < 0) el.classList.add('is-revealed');
    });
    var reveal = new IntersectionObserver(
      function (entries) {
        entries.forEach(function (entry) {
          if (!entry.isIntersecting) return;
          entry.target.classList.add('is-revealed');
          reveal.unobserve(entry.target);
        });
      },
      { rootMargin: '0px 0px -10% 0px' },
    );
    below.forEach(function (el) {
      reveal.observe(el);
    });
  }

  // ------------------------------------------------------------ 数字のカウントアップ
  function formatNumber(n) {
    return n.toLocaleString('ja-JP');
  }
  var counters = Array.prototype.slice.call(document.querySelectorAll('[data-count-to]'));
  if ('IntersectionObserver' in window && !reduceMotion && counters.length) {
    var count = new IntersectionObserver(
      function (entries) {
        entries.forEach(function (entry) {
          if (!entry.isIntersecting) return;
          count.unobserve(entry.target);
          var el = entry.target;
          var to = parseInt(el.getAttribute('data-count-to'), 10);
          if (!isFinite(to)) return;
          var start = null;
          var duration = 1400;
          function step(t) {
            if (start === null) start = t;
            var p = Math.min((t - start) / duration, 1);
            var eased = 1 - Math.pow(1 - p, 3);
            el.textContent = formatNumber(Math.round(to * eased));
            if (p < 1) window.requestAnimationFrame(step);
          }
          el.textContent = '0';
          window.requestAnimationFrame(step);
        });
      },
      { threshold: 0.6 },
    );
    counters.forEach(function (el) {
      count.observe(el);
    });
  }

  // ------------------------------------------------------------ 料金の月払い・年払い
  var billing = document.querySelector('[data-billing]');
  if (billing) {
    billing.hidden = false;
    var buttons = Array.prototype.slice.call(billing.querySelectorAll('[data-billing-option]'));
    buttons.forEach(function (button) {
      button.addEventListener('click', function () {
        var mode = button.getAttribute('data-billing-option');
        buttons.forEach(function (b) {
          b.setAttribute('aria-pressed', String(b === button));
        });
        document.querySelectorAll('[data-price-' + mode + ']').forEach(function (el) {
          el.textContent = el.getAttribute('data-price-' + mode);
          el.classList.remove('is-changing');
          void el.offsetWidth; // アニメーションをやり直す
          el.classList.add('is-changing');
        });
        document.querySelectorAll('[data-note-' + mode + ']').forEach(function (el) {
          el.textContent = el.getAttribute('data-note-' + mode);
        });
      });
    });
  }

  // ------------------------------------------------------------ スマホの固定の申し込みボタン
  // 申し込みのセクション（とその下のフォーム）が見えている間は隠す
  var stickyCta = document.querySelector('[data-sticky-cta]');
  var contact = document.getElementById('contact');
  if (stickyCta && contact && 'IntersectionObserver' in window) {
    var targets = [contact];
    if (contact.nextElementSibling) targets.push(contact.nextElementSibling);
    var visible = new Set();
    var hide = new IntersectionObserver(function (entries) {
      entries.forEach(function (entry) {
        if (entry.isIntersecting) visible.add(entry.target);
        else visible.delete(entry.target);
      });
      stickyCta.classList.toggle('is-hidden', visible.size > 0 || window.scrollY < 300);
    });
    targets.forEach(function (t) {
      hide.observe(t);
    });
    window.addEventListener(
      'scroll',
      function () {
        stickyCta.classList.toggle('is-hidden', visible.size > 0 || window.scrollY < 300);
      },
      { passive: true },
    );
    stickyCta.classList.toggle('is-hidden', window.scrollY < 300);
  }
})();
