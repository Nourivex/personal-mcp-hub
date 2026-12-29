(function () {
  var search = document.getElementById('tool-search');
  var filters = document.querySelectorAll('[data-access-filter]');
  var access = 'all';

  function apply() {
    var words = search.value.trim().toLowerCase();
    var found = 0;
    document.querySelectorAll('.kind').forEach(function (kind) {
      var shown = 0;
      kind.querySelectorAll('.tool').forEach(function (tool) {
        var match = (access === 'all' || tool.dataset.access === access) && tool.dataset.search.indexOf(words) >= 0;
        tool.hidden = !match;
        if (match) shown++;
      });
      kind.hidden = !shown;
      found += shown;
    });
    document.getElementById('no-tools').hidden = found > 0;
  }
  search.addEventListener('input', apply);
  filters.forEach(function (b) {
    b.addEventListener('click', function () {
      access = b.dataset.accessFilter;
      filters.forEach(function (o) { o.setAttribute('aria-pressed', String(o === b)); });
      apply();
    });
  });
})();
