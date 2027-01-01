// Checks as the app does it that an archive was signed with the key of this repository, and prints latest.json for it.
// usage: node scripts/latest-json.mjs <archive, with its signature beside it> <version> <file with the notes>
import { createHash, createPublicKey, verify } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { basename, join } from 'node:path';

const RELEASES = 'https://github.com/Gaivoronsky/tandem/releases/download';
const [archive, version, notes] = process.argv.slice(2);
if (!notes) throw new Error('usage: node scripts/latest-json.mjs <archive> <version> <file with the notes>');
const { plugins } = JSON.parse(readFileSync(join(import.meta.dirname, '../frontend/src-tauri/tauri.conf.json'), 'utf8'));

/** The files of minisign, https://jedisct1.github.io/minisign/#signature-format. Tauri has all of them in Base64 once more. */
const linesOf = (file) => Buffer.from(file, 'base64').toString('utf8').split('\n');
/** Two letters for the algorithm, eight bytes for the number of the key, and the key or the signature itself */
function partsOf(line = '') {
  const bytes = Buffer.from(line, 'base64');
  return { algorithm: bytes.toString('latin1', 0, 2), number: bytes.toString('hex', 2, 10), rest: bytes.subarray(10) };
}

function isSigned(data, signature) {
  const [, key] = linesOf(plugins.updater.pubkey);
  const [, signed, comment = '', signedComment = ''] = linesOf(signature);
  const [own, made] = [partsOf(key), partsOf(signed)];
  if (own.rest.length !== 32) throw new Error('There is no public key in tauri.conf.json');
  if (own.number !== made.number) return false;
  const publicKey = createPublicKey({ key: Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), own.rest]), format: 'der', type: 'spki' });
  const content = made.algorithm === 'ED' ? createHash('blake2b512').update(data).digest() : data;
  const whole = Buffer.concat([made.rest, Buffer.from(comment.replace('trusted comment: ', ''))]);
  return verify(null, content, publicKey, made.rest) && verify(null, whole, publicKey, Buffer.from(signedComment, 'base64'));
}

const signature = readFileSync(`${archive}.sig`, 'utf8').trim();
if (!isSigned(readFileSync(archive), signature)) throw new Error('The signature does not fit to the public key in tauri.conf.json');
const text = readFileSync(notes, 'utf8').trim();
if (!text) throw new Error('The notes are empty');
const url = `${RELEASES}/v${version}/${basename(archive)}`;
console.log(JSON.stringify({ version, notes: text, pub_date: new Date().toISOString(), platforms: { 'darwin-aarch64': { signature, url } } }, null, 2));
