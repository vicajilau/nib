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
