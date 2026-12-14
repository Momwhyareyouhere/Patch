document.getElementById('themeBtn').onclick = () => {
  const light = document.documentElement.classList.toggle('light');
  try { localStorage.setItem('docs-theme', light ? 'light' : 'dark'); } catch {}
};

// Show the newest release. If GitHub can't be reached, the links go to its release page instead.
fetch('https://api.github.com/repos/Momwhyareyouhere/Patch/releases/latest')
  .then((r) => r.json())
  .then((rel) => {
    const found = [...document.querySelectorAll('[data-end]')].map((a) => [a, rel.assets.find((f) => f.name.endsWith(a.dataset.end))]);
    if (found.some(([, f]) => !f)) return;
    for (const [a, f] of found) {
      a.href = f.browser_download_url;
      a.textContent = f.name;
      const mb = f.size / 1e6;
      a.closest('tr').lastElementChild.textContent = (mb < 10 ? mb.toFixed(1) : Math.round(mb)) + ' MB';
    }
    for (const el of document.querySelectorAll('[data-file]')) {
      el.textContent = rel.assets.find((f) => f.name.endsWith(el.dataset.file)).name;
    }
    document.getElementById('ver').textContent = rel.tag_name.replace('v', '');
  })
  .catch(() => {});

// The sidebar is always open on wide screens and folds away on small ones.
const side = document.getElementById('side');
const wide = matchMedia('(min-width: 901px)');
const fit = () => { side.open = wide.matches; };
wide.addEventListener('change', fit);
fit();

const links = [...side.querySelectorAll('a')];
const targets = links.map((a) => document.querySelector(a.getAttribute('href')));
links.forEach((a) => { a.addEventListener('click', () => { if (!wide.matches) side.open = false; }); });

const mark = () => {
  const atEnd = innerHeight + scrollY >= document.documentElement.scrollHeight - 2;
  let now = 0;
  targets.forEach((t, i) => { if (t.getBoundingClientRect().top < 110) now = i; });
  if (atEnd && scrollY > 0) now = links.length - 1;
  links.forEach((a, i) => {
    if (i !== now) a.removeAttribute('aria-current');
    else if (!a.hasAttribute('aria-current')) {
      a.setAttribute('aria-current', 'true');
      // Keep the current link in view without moving the page.
      if (wide.matches) side.scrollTop = a.offsetTop - side.clientHeight / 2;
    }
  });
};
addEventListener('scroll', mark, { passive: true });
addEventListener('load', mark);
mark();
