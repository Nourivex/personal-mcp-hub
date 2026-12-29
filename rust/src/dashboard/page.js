(function () {
  var root = document.documentElement;
  var lang = function () { return root.getAttribute('data-lang') === 'id' ? 'id' : 'en'; };
  var all = function (sel, fn) { Array.prototype.forEach.call(document.querySelectorAll(sel), fn); };

  function show(view) {
    root.setAttribute('data-view', view);
    sessionStorage.setItem('mcp-view', view);
    all('.tabs a', function (a) {
      if (a.getAttribute('href') === '#' + view) a.setAttribute('aria-current', 'page');
      else a.removeAttribute('aria-current');
    });
  }
  all('.tabs a', function (a) {
    a.addEventListener('click', function (e) {
      e.preventDefault();
      history.replaceState(null, '', a.getAttribute('href'));
      show(a.getAttribute('href').slice(1));
      window.scrollTo(0, 0);
    });
  });
  show(root.getAttribute('data-view'));
  window.addEventListener('hashchange', function () {
    var view = location.hash.slice(1);
    if (document.querySelector('.tabs a[href="#' + CSS.escape(view) + '"]')) show(view);
  });

  // Server times are UTC; show them in the reader's own time.
  function times() {
    all('time[datetime]', function (t) {
      var d = new Date(t.getAttribute('datetime'));
      if (isNaN(d)) return;
      var opts = t.hasAttribute('data-date')
        ? { day: 'numeric', month: 'short', year: 'numeric' }
        : { hour: '2-digit', minute: '2-digit', second: '2-digit' };
      t.textContent = new Intl.DateTimeFormat(lang() === 'id' ? 'id-ID' : 'en-GB', opts).format(d);
      t.title = d.toLocaleString();
    });
  }
  times();
  document.getElementById('lang-toggle').addEventListener('click', times);

  all('[data-open]', function (b) {
    b.addEventListener('click', function () { document.getElementById(b.dataset.open).showModal(); });
  });
  all('dialog', function (d) {
    // Pressing on the backdrop closes; dragging a text selection out does not.
    var down = false;
    d.addEventListener('mousedown', function (e) { down = e.target === d; });
    d.addEventListener('click', function (e) { if (down && e.target === d) d.close(); });
    d.querySelector('[data-close]').addEventListener('click', function () { d.close(); });
  });

  all('[data-confirm-en]', function (b) {
    b.addEventListener('click', function (e) {
      if (!confirm(b.getAttribute('data-confirm-' + lang()))) e.preventDefault();
    });
  });

  all('[data-copy]', function (b) {
    b.addEventListener('click', function () {
      var input = document.getElementById(b.dataset.copy);
      var label = b.querySelector('span');
      var done = function () {
        label.textContent = lang() === 'id' ? 'Tersalin' : 'Copied';
        setTimeout(function () { label.textContent = label.getAttribute('data-i18n-' + lang()); }, 1400);
      };
      if (navigator.clipboard) navigator.clipboard.writeText(input.value).then(done, function () { input.select(); });
      else input.select();
    });
  });

  var provider = document.getElementById('ai-provider');
  if (provider) {
    var base = document.getElementById('ai-base');
    var sync = function () {
      base.closest('.field').hidden = provider.value !== 'custom';
      base.required = provider.value === 'custom';
    };
    provider.addEventListener('change', sync);
    sync();
  }

  all('.seg button', function (b) {
    b.addEventListener('click', function () {
      document.querySelector('.log').setAttribute('data-filter', b.dataset.filter);
      all('.seg button', function (o) { o.setAttribute('aria-pressed', String(o === b)); });
    });
  });

  var menu = document.querySelector('.menu');
  document.addEventListener('click', function (e) { if (!menu.contains(e.target)) menu.open = false; });
  document.addEventListener('keydown', function (e) { if (e.key === 'Escape') menu.open = false; });
})();
