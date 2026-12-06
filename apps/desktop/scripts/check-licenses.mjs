import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ALLOWED_LICENSES = new Set([
  'MIT',
  'Apache-2.0',
  'Apache-2.0 WITH LLVM-exception',
  'BSD-2-Clause',
  'BSD-3-Clause',
  'ISC',
  'Zlib',
  'Unicode-3.0',
  '0BSD',
  'CC0-1.0',
]);

function tokenizeSpdx(expr) {
  const tokens = [];
  let i = 0;
  while (i < expr.length) {
    const ch = expr[i];
    if (/\s/.test(ch)) {
      i++;
      continue;
    }
    if (ch === '(' || ch === ')') {
      tokens.push(ch);
      i++;
      continue;
    }
    let j = i;
    while (j < expr.length && !/[\s()]/.test(expr[j])) {
      j++;
    }
    tokens.push(expr.slice(i, j));
    i = j;
  }
  return tokens;
}

function isPermittedSpdx(expr) {
  if (typeof expr !== 'string' || expr.trim().length === 0) {
    return false;
  }
  const normalized = expr.trim();
  if (ALLOWED_LICENSES.has(normalized)) {
    return true;
  }
  const tokens = tokenizeSpdx(normalized);
  let pos = 0;

  function parseOr() {
    let ok = parseAnd();
    while (pos < tokens.length && tokens[pos] === 'OR') {
      pos++;
      const rhs = parseAnd();
      ok = ok || rhs;
    }
    return ok;
  }

  function parseAnd() {
    let ok = parseAtom();
    while (pos < tokens.length && tokens[pos] === 'AND') {
      pos++;
      const rhs = parseAtom();
      ok = ok && rhs;
    }
    return ok;
  }

  function parseAtom() {
    if (pos >= tokens.length) {
      throw new Error(`unexpected end of SPDX expression: ${expr}`);
    }
    if (tokens[pos] === '(') {
      pos++;
      const inner = parseOr();
      if (tokens[pos] !== ')') {
        throw new Error(`unclosed '(' in SPDX expression: ${expr}`);
      }
      pos++;
      return inner;
    }
    const id = tokens[pos++];
    if (pos + 1 < tokens.length && tokens[pos] === 'WITH') {
      const exception = tokens[pos + 1];
      pos += 2;
      return ALLOWED_LICENSES.has(`${id} WITH ${exception}`);
    }
    return ALLOWED_LICENSES.has(id);
  }

  try {
    const result = parseOr();
    return pos === tokens.length && result;
  } catch {
    return false;
  }
}

const here = dirname(fileURLToPath(import.meta.url));
const lockPath = resolve(here, '..', 'package-lock.json');
const lock = JSON.parse(readFileSync(lockPath, 'utf8'));
const packages = lock.packages ?? {};

const violations = [];
let checked = 0;

for (const [pkgPath, meta] of Object.entries(packages)) {
  if (!pkgPath || meta.dev === true) {
    continue;
  }
  checked++;
  const license = typeof meta.license === 'string' ? meta.license : '';
  if (!isPermittedSpdx(license)) {
    violations.push({
      package: pkgPath,
      version: meta.version ?? 'unknown',
      license: license || 'MISSING',
    });
  }
}

if (violations.length > 0) {
  console.error('Disallowed or missing runtime npm dependency licenses found:');
  for (const v of violations) {
    console.error(`  - ${v.package}@${v.version}: ${v.license}`);
  }
  process.exit(1);
}

console.log(`npm runtime license check passed (${checked} non-dev packages verified).`);
