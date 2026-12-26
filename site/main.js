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
