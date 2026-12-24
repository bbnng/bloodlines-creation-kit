"""Builds the release archive from the finished program.

Usage (after `cargo build --release -p bck-app`): python tools/package_release.py [tag]
Writes dist/Bloodlines-Creation-Kit-<version>.zip. With a tag, the version in Cargo.toml has to be the same.

A compiler writes the folders it worked in into the program. Releases are therefore built by the GitHub
workflow; an archive made on another computer is called "-local" and is only for trying it out.
"""
import json
import os
import re
import subprocess
import sys
import zipfile

os.chdir(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EXE = 'target/release/bck-app.exe'
FOLDER = 'Bloodlines Creation Kit/'
TARGET = 'x86_64-pc-windows-msvc'
MIT = '''Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.'''


def read(path):
    with open(path, encoding='utf-8', errors='replace') as f:
        return f.read().replace('\r\n', '\n').strip()


def libraries():
    """The packages that end up in the program."""
    meta = json.loads(subprocess.run(['cargo', 'metadata', '--format-version', '1', '--locked', '--filter-platform', TARGET],
                                     capture_output=True, check=True).stdout)
    packages = {p['id']: p for p in meta['packages']}
    nodes = {n['id']: n for n in meta['resolve']['nodes']}
    todo, seen = [i for i, p in packages.items() if p['name'] == 'bck-app'], set()
    while todo:
        i = todo.pop()
        if i not in seen:
            seen.add(i)
            todo += [d['pkg'] for d in nodes[i]['deps'] if any(k['kind'] is None for k in d['dep_kinds'])]
    return sorted((packages[i] for i in seen if packages[i]['source']), key=lambda p: (p['name'], p['version']))


def license_files(package):
    """A package's own license texts, or those of the repository it is a part of."""
    folder = os.path.dirname(package['manifest_path'])
    while True:
        found = [f for f in sorted(os.listdir(folder)) if re.match(r'(?i)(un)?licen[sc]e|copying|notice|third[-_]party|ofl', f)
                 and os.path.isfile(os.path.join(folder, f))]
        if found or not package['source'].startswith('git+') or os.path.exists(os.path.join(folder, '.git')):
            return [os.path.join(folder, f) for f in found]
        up = os.path.dirname(folder)
        if up == folder:
            return []
        folder = up


def licenses():
    texts, lines = {}, []
    for p in libraries():
        name = f"{p['name']} {p['version']}"
        lines.append(f"{name}: {p['license'] or 'see its text below'}" + (f", {p['repository']}" if p['repository'] else ''))
        files = license_files(p)
        if not files:
            if 'MIT' not in (p['license'] or '') and 'Apache-2.0' not in (p['license'] or ''):
                raise SystemExit(f'{name} comes without the text of its license')
            by = ', '.join(re.sub(r'\s*<.*?>', '', a) for a in p['authors']) or f"the authors of {p['name']}"
            if 'MIT' in p['license']:
                texts.setdefault(f'Copyright (c) {by}\n\n{MIT}', []).append(name)
            else:
                texts.setdefault(f'Copyright (c) {by}\n\nLicensed under the Apache License, Version 2.0: its text is in this file.', []).append(name)
        for f in files:
            texts.setdefault(read(f), []).append(name)
    if not any('TERMS AND CONDITIONS FOR USE, REPRODUCTION' in t for t in texts):
        raise SystemExit('the text of the Apache License is missing')
    line = '=' * 100
    out = ['The libraries in Bloodlines Creation Kit, and their licenses', '', *lines]
    for text, names in texts.items():
        out += ['', line, 'For: ' + ', '.join(dict.fromkeys(names)), line, '', text]
    return '\n'.join(out) + '\n', len(lines)


version = re.search(r'^version\s*=\s*"(.+?)"', read('Cargo.toml'), re.M).group(1)
tag = sys.argv[1] if len(sys.argv) > 1 else ''
if tag and re.sub('^[ab]', '', tag) not in (version, version.removesuffix('.0')):
    raise SystemExit(f'tag {tag} does not match version {version} in Cargo.toml')
if not os.path.exists(EXE):
    raise SystemExit(f'{EXE} is missing: run cargo build --release -p bck-app first')
in_workflow = os.environ.get('GITHUB_ACTIONS') == 'true'
with open(EXE, 'rb') as f:
    needs_runtime = re.search(rb'(?i)vcruntime\d+\.dll', f.read())
if in_workflow and needs_runtime:
    raise SystemExit('the program needs the C++ runtime: build it with RUSTFLAGS=-C target-feature=+crt-static')

texts, count = licenses()
guide = [f'{folder}/{f}' for folder in ('docs', 'docs/images') for f in sorted(os.listdir(folder)) if os.path.isfile(f'{folder}/{f}')]
os.makedirs('dist', exist_ok=True)
archive = f"dist/Bloodlines-Creation-Kit-{tag or version}{'' if in_workflow else '-local'}.zip"
with zipfile.ZipFile(archive, 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for source, name in ((EXE, 'bck-app.exe'), ('README.md', 'README.md'), *((f, f) for f in guide), ('LICENSE', 'LICENSE.txt'),
                         ('NOTICE', 'NOTICE.txt'), ('THIRD-PARTY.md', 'THIRD-PARTY.md')):
        z.write(source, FOLDER + name)
    z.writestr(FOLDER + 'Licenses of libraries.txt', texts)
print(f'{archive}: {os.path.getsize(archive)} bytes, licenses of {count} libraries')
