// Loaded before the app bundle: reports errors to the terminal running Patch,
// so a broken page is never just a silent blank window.
(function () {
  function log(level, message) {
    try {
      window.__TAURI_INTERNALS__.invoke('frontend_log', { level: level, message: String(message) });
    } catch (e) {}
  }
  window.addEventListener('error', function (e) {
    var where = e.filename ? ' (' + e.filename + ':' + e.lineno + ')' : '';
    log('error', (e.error && e.error.stack) || (e.message + where));
  });
  window.addEventListener('unhandledrejection', function (e) {
    var r = e.reason;
    log('error', 'Unhandled promise rejection: ' + ((r && r.stack) || r));
  });
  window.__patchLog = log;
})();
