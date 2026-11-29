/*
 * The owner link page: the code travels in the URL fragment, which the browser
 * never sends to a server, a proxy or a log. This script moves it into the
 * form's hidden field, enables the button and clears the fragment from the
 * address bar. With no fragment the button stays disabled and the expired
 * message shows.
 */
(function () {
  var form = document.getElementById('owner-link-form');
  if (!form) return;
  var field = document.getElementById('owner-link-code');
  var button = document.getElementById('owner-link-submit');
  var error = document.getElementById('owner-link-error');
  var code = window.location.hash.replace(/^#/, '');
  if (code) {
    field.value = code;
    button.disabled = false;
    history.replaceState(null, '', window.location.pathname + window.location.search);
  } else {
    error.hidden = false;
  }
})();
