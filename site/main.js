// Copy buttons for the command blocks.
document.querySelectorAll('.code button').forEach((button) => {
  button.addEventListener('click', async () => {
    const text = button.parentElement.querySelector('pre').innerText.trim();
    try {
      await navigator.clipboard.writeText(text);
      const original = button.textContent;
      button.textContent = button.dataset.done || 'Copied';
      setTimeout(() => (button.textContent = original), 1600);
    } catch {
      // Clipboard access can be refused; the text stays selectable.
    }
  });
});

// The commands to install Nib depend on the distribution. The page shows one tab for each, and
// starts on the one the browser says it is on (only some browsers put the distribution in
// their user agent) or on the one picked last time. Without this script every distribution is
// listed one after the other.
(() => {
  const group = document.querySelector('.distros');
  if (!group) return;
  const panels = [...group.querySelectorAll('.distro')];
  if (panels.length < 2) return;
  const names = panels.map((panel) => panel.dataset.distro);
  let chosen = null;
  try {
    chosen = localStorage.getItem('nib-distro');
  } catch {
    // Storage can be unavailable; the browser's own hint is used then.
  }
  if (!names.includes(chosen)) {
    const agent = navigator.userAgent;
    chosen = /Fedora|Red Hat|CentOS/i.test(agent) && names.includes('fedora') ? 'fedora' : 'deb';
  }
  const list = document.createElement('div');
  list.className = 'tablist';
  list.setAttribute('role', 'tablist');
  list.setAttribute('aria-label', group.dataset.label || '');
  const tabs = panels.map((panel) => {
    const tab = document.createElement('button');
    tab.type = 'button';
    tab.setAttribute('role', 'tab');
    tab.textContent = panel.querySelector('h4').textContent;
    tab.addEventListener('click', () => select(panel.dataset.distro, true));
    list.appendChild(tab);
    return tab;
  });
  function select(name, remember) {
    panels.forEach((panel, i) => {
      const on = panel.dataset.distro === name;
      panel.classList.toggle('on', on);
      tabs[i].setAttribute('aria-selected', String(on));
      tabs[i].tabIndex = on ? 0 : -1;
    });
    if (!remember) return;
    try {
      localStorage.setItem('nib-distro', name);
    } catch {
      // The choice is just not remembered.
    }
  }
  list.addEventListener('keydown', (event) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (!step) return;
    const next = (tabs.indexOf(document.activeElement) + step + tabs.length) % tabs.length;
    tabs[next].focus();
    select(names[next], true);
    event.preventDefault();
  });
  group.insertBefore(list, group.firstChild);
  group.classList.add('tabs-on');
  select(chosen, false);
})();

// A language picked by hand is remembered, so the root page stops choosing one from the
// browser's languages (see the script in the head of the English page).
document.querySelectorAll('.langs a').forEach((link) => {
  link.addEventListener('click', () => {
    try {
      localStorage.setItem('nib-lang', link.getAttribute('hreflang').toLowerCase().split('-')[0]);
    } catch {
      // Storage can be unavailable; the browser's language is used then.
    }
  });
});

// Release dates are written as 2026-12-22 and shown in the reader's language.
document.querySelectorAll('time[datetime]').forEach((time) => {
  const date = new Date(time.getAttribute('datetime') + 'T00:00:00');
  if (Number.isNaN(date.getTime())) return;
  try {
    time.textContent = new Intl.DateTimeFormat(document.documentElement.lang, {
      year: 'numeric',
      month: 'long',
      day: 'numeric',
    }).format(date);
  } catch {
    // An unknown language tag keeps the date as written.
  }
});

// Things fade in as they are scrolled to, and the cards light up under the pointer. Both are
// decoration: without this script, or with reduced motion, the page is shown as it is.
(() => {
  const motion = !window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  if (motion && 'IntersectionObserver' in window) {
    document.documentElement.classList.add('js');
    const seen = new IntersectionObserver((entries) => {
      entries.forEach((entry) => {
        if (!entry.isIntersecting) return;
        entry.target.classList.add('in');
        seen.unobserve(entry.target);
      });
    }, { threshold: 0.12 });
    document.querySelectorAll('.card, .step, details, .screenshot, section > .wrap > h2, .compare').forEach((el) => {
      el.classList.add('reveal');
      seen.observe(el);
    });
  }
  document.querySelectorAll('.card').forEach((card) => {
    card.addEventListener('pointermove', (event) => {
      const box = card.getBoundingClientRect();
      card.style.setProperty('--mx', event.clientX - box.left + 'px');
      card.style.setProperty('--my', event.clientY - box.top + 'px');
    });
  });
})();

// A link to one answer (page-of-questions/#black-picture) opens it, and opening an answer puts
// its link in the address bar, so that it can be copied.
(() => {
  const open = () => {
    const target = location.hash.length > 1 && document.getElementById(location.hash.slice(1));
    if (target && target.tagName === 'DETAILS') {
      target.open = true;
      target.scrollIntoView();
    }
  };
  open();
  addEventListener('hashchange', open);
  // The toggle event does not bubble, but it can be caught on the way down.
  document.addEventListener('toggle', (event) => {
    const el = event.target;
    if (el.tagName === 'DETAILS' && el.id && el.open) history.replaceState(null, '', '#' + el.id);
  }, true);
})();
