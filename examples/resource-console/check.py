"""Build and inspect the static example using the supplied Nulang CLI."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from html.parser import HTMLParser

class Page(HTMLParser):
    def __init__(self, path):
        super().__init__()
        self.tags = []
        self.feed(path.read_text())
    def handle_starttag(self, tag, attrs):
        self.tags.append((tag, dict(attrs)))
    def has(self, tag, **attrs):
        return any(t == tag and all(a.get(k) == v for k, v in attrs.items()) for t, a in self.tags)

root = Path(__file__).resolve().parent
repo = root.parents[1]
with tempfile.TemporaryDirectory(prefix='resource-console-') as tmp:
    app = Path(tmp) / 'app'
    shutil.copytree(root, app, ignore=shutil.ignore_patterns('dist', '__pycache__'))
    subprocess.run([str(Path(sys.argv[1]).resolve()), 'nula', 'build', '--web'], cwd=app,
                   env={**os.environ, 'NULANG_STDLIB': str(repo / 'src/stdlib')}, check=True, timeout=60)
    dist = app / 'dist'
    index = Page(dist / 'index.html')
    details = [p for p in dist.rglob('*.html') if p != dist / 'index.html' and 'Deployment details' in p.read_text()]
    assert len(details) == 1, details
    detail = Page(details[0])
    assert index.has('a', href='/deployments/demo-01')
    assert index.has('table') and index.has('caption') and index.has('th', scope='col')
    assert detail.has('a', href='/') and detail.has('dl') and detail.has('dt') and detail.has('dd')
    assert detail.has('time', datetime='2026-01-01T00:00:00Z')
    for p in [dist / 'index.html', details[0]]:
        assert 'Illustrative sandbox fixture' in p.read_text()
    assert (dist / 'style.css').is_file()
    print('Resource console static build and semantic HTML checks passed')
