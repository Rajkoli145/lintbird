'use strict';

// Copy buttons: copy the command or code block that sits in the same window.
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
  const container = button.closest('.window, .command-bar');
  if (!container) return;
  const source =
    container.querySelector('pre.cmd-block') ||
    container.querySelector('pre code') ||
    container.querySelector('pre');
  if (!source) return;
  const label = button.textContent;
  const ok = await copyText(source.innerText.trim());
  button.textContent = ok ? 'Copied' : 'Press Ctrl+C';
  button.classList.toggle('copied', ok);
  window.setTimeout(() => {
    button.textContent = label;
    button.classList.remove('copied');
  }, 1600);
});

// Tool tabs: click or arrow keys switch the visible example panel.
const tabs = Array.from(document.querySelectorAll('.tool-tab'));
const panels = Array.from(document.querySelectorAll('.tool-panel'));

function selectTool(name, moveFocus) {
  tabs.forEach((tab) => {
    const active = tab.dataset.tool === name;
    tab.classList.toggle('is-active', active);
    tab.setAttribute('aria-selected', active ? 'true' : 'false');
    tab.tabIndex = active ? 0 : -1;
    if (active && moveFocus) tab.focus();
  });
  panels.forEach((panel) => {
    const active = panel.dataset.panel === name;
    panel.classList.toggle('is-active', active);
    panel.hidden = !active;
  });
}

tabs.forEach((tab, index) => {
  tab.addEventListener('click', () => selectTool(tab.dataset.tool, false));
  tab.addEventListener('keydown', (event) => {
    let next = -1;
    if (event.key === 'ArrowDown' || event.key === 'ArrowRight') {
      next = (index + 1) % tabs.length;
    } else if (event.key === 'ArrowUp' || event.key === 'ArrowLeft') {
      next = (index - 1 + tabs.length) % tabs.length;
    } else if (event.key === 'Home') {
      next = 0;
    } else if (event.key === 'End') {
      next = tabs.length - 1;
    }
    if (next >= 0) {
      event.preventDefault();
      selectTool(tabs[next].dataset.tool, true);
    }
  });
});

if (tabs.length > 0) {
  selectTool('search', false);
}
