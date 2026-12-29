// Theme, language, copy buttons and tabs. Every page loads this first.
(function () {
  var root = document.documentElement;
  var all = function (sel, fn) { Array.prototype.forEach.call(document.querySelectorAll(sel), fn); };

  function applyLang(lang) {
    root.setAttribute('data-lang', lang);
    root.lang = lang;
    all('#lang-label', function (l) { l.textContent = lang.toUpperCase(); });
    all('[data-i18n-en]', function (el) { el.textContent = el.getAttribute('data-i18n-' + lang); });
  }
  all('#lang-toggle', function (b) {
    b.addEventListener('click', function () {
      var next = root.getAttribute('data-lang') === 'id' ? 'en' : 'id';
      localStorage.setItem('mcp-lang', next);
      applyLang(next);
    });
  });
  all('a[hreflang]', function (a) {
    a.addEventListener('click', function () { localStorage.setItem('mcp-lang', a.hreflang); });
  });
  all('#theme-toggle', function (b) {
    b.addEventListener('click', function () {
      var next = root.getAttribute('data-theme') === 'dark' ? 'light' : 'dark';
      root.setAttribute('data-theme', next);
      localStorage.setItem('mcp-theme', next);
    });
  });
  applyLang(root.getAttribute('data-lang') === 'id' ? 'id' : 'en');

  all('[data-copy]', function (b) {
    b.addEventListener('click', function () {
      var source = document.getElementById(b.dataset.copy);
      var label = b.querySelector('span');
      var done = function () {
        label.textContent = root.lang === 'id' ? 'Tersalin' : 'Copied';
        setTimeout(function () { label.textContent = label.getAttribute('data-i18n-' + root.lang); }, 1400);
      };
      var select = function () { getSelection().selectAllChildren(source); if (source.select) source.select(); };
      if (navigator.clipboard) navigator.clipboard.writeText(source.value || source.textContent).then(done, select);
      else select();
    });
  });

  // Buttons in one .seg switch the panels named in aria-controls.
  all('.seg [aria-controls]', function (b) {
    b.addEventListener('click', function () {
      Array.prototype.forEach.call(b.parentNode.children, function (o) {
        o.setAttribute('aria-pressed', String(o === b));
        document.getElementById(o.getAttribute('aria-controls')).hidden = o !== b;
      });
    });
  });
})();
