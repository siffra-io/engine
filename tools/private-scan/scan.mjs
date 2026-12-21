// Fails when a tracked file holds something that must not be in this
// repository: a key or token, a private path or link, an internal ticket
// number, the old crate folder, or one of the private words. The private
// words are kept as SHA-256 hashes of the lowercase word, so this file
// doesn't publish them. Run from the repository root: `node tools/private-scan/scan.mjs`.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';

const PATTERNS = [
  ['a GitHub token', /\b(ghp|gho|ghs|ghu)_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{20,}/],
  ['an npm token', /\bnpm_[A-Za-z0-9]{36}\b/],
  ['an AWS key', /\bAKIA[0-9A-Z]{16}\b/],
  ['an Anthropic key', /sk-ant-[A-Za-z0-9_-]{20,}/],
  ['an OpenAI key', /\bsk-(proj-)?[A-Za-z0-9]{32,}/],
  ['a Linear API key', /lin_api_[A-Za-z0-9]{20,}/],
  ['a Slack token', /\bxox[abprs]-[A-Za-z0-9-]{10,}/],
  ['a private key', /-----BEGIN [A-Z ]*PRIVATE KEY-----/],
  ['a mounted path', /\/mnt\//],
  ['a claude.ai link', /claude\.ai\/(artifact|code|project|chat)/],
  ['an internal ticket number', /\bGRID-\d+/],
  ['the old crate folder', /\bengine2\//],
];

const PRIVATE_WORDS = new Set([
  '6ee4ce15c003cbf05768ce22b0763e25fea434225505d7d9f0ad0e4ae7e34c3b',
  '865557c82a6d9ce4ce63cf4caa9779e50ac9e5d36d3b1f679698cd28169f2fd6',
  'bbdbcbad1445bee0255a5f25a4cb531b96a179e088a675a52a488dd277206b82',
  '36615bc52261a5dbcfc0a5f5a2fbe3b45319133786c0557b46cd2ab43dd64fab',
]);

/** Golden files of earlier file versions: never changed once published (R231), so they keep what they hold. */
const ALLOWED = [/^engine\/tests\/files\/0\.[678]\//];

const files = execFileSync('git', ['ls-files', '-z'], { encoding: 'utf8' }).split('\0').filter(Boolean);
const hashed = new Map();
const isPrivate = (word) => {
  let hit = hashed.get(word);
  if (hit === undefined) {
    hit = PRIVATE_WORDS.has(createHash('sha256').update(word).digest('hex'));
    hashed.set(word, hit);
  }
  return hit;
};

const hits = [];
for (const file of files) {
  if (ALLOWED.some((allowed) => allowed.test(file))) continue;
  const text = readFileSync(file).toString('latin1');
  const lineOf = (index) => text.slice(0, index).split('\n').length;
  for (const [what, pattern] of PATTERNS) {
    const match = pattern.exec(text);
    if (match) hits.push(`${file}:${lineOf(match.index)}: ${what}`);
  }
  for (const match of text.matchAll(/[A-Za-z0-9]+/g)) {
    if (isPrivate(match[0].toLowerCase())) {
      hits.push(`${file}:${lineOf(match.index)}: a private word`);
      break;
    }
  }
}

if (hits.length) {
  console.error(`${hits.length} finding(s) of something that must not be here:\n${hits.join('\n')}`);
  process.exit(1);
}
console.log(`private scan: ${files.length} files, nothing found`);
