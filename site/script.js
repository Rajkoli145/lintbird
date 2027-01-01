'use strict';

function legacyCopy(text) {
  const area = document.createElement('textarea');
  area.value = text;
  area.setAttribute('readonly', '');
  area.style.position = 'fixed';
  area.style.opacity = '0';
  document.body.appendChild(area);
  area.select();
  let ok = false;
  try {
    ok = document.execCommand('copy');
  } catch {
    ok = false;
  }
  document.body.removeChild(area);
  return ok;
}

async function copyText(text) {
  if (navigator.clipboard && window.isSecureContext) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      return legacyCopy(text);
    }
  }
  return legacyCopy(text);
}

document.addEventListener('click', async (event) => {
  const button = event.target.closest('[data-copy]');
  if (!button) return;
  const container = button.closest('.code-block, .config-card');
  const code = container && container.querySelector('pre code, pre');
  if (!code) return;
  const label = button.textContent;
  const ok = await copyText(code.innerText.trim());
  button.textContent = ok ? 'Copied' : 'Press Ctrl+C';
  button.classList.toggle('copied', ok);
  window.setTimeout(() => {
    button.textContent = label;
    button.classList.remove('copied');
  }, 1600);
});
