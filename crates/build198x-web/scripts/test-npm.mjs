// Runs the built @build198x/web (crates/build198x-web/pkg) over the shared
// image-lint fixtures and checks every case breaks exactly the rules
// cases.json lists, the same check `build198x image lint` passes in
// crates/build198x/tests/image_lint_cli.rs. It then encodes the jar sprite
// and checks the bytes equal the goldens `build198x image sprite` is held to
// in crates/build198x/tests/image_sprite_cli.rs, and reduces the enlarged
// jar fixtures as crates/build198x/tests/image_descale_cli.rs does. Last, it
// builds a BASIC listing for each machine. Run scripts/build-npm.sh first.
//
//   node crates/build198x-web/scripts/test-npm.mjs
import { readFileSync } from 'node:fs';
import { inflateSync } from 'node:zlib';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const pkg = join(here, '..', 'pkg');
const fixtures = join(here, '..', '..', 'build198x', 'tests', 'fixtures', 'image-lint', 'sinclair-zx-spectrum');
const descaleFixtures = join(here, '..', '..', 'build198x', 'tests', 'fixtures', 'image-descale');
const goldens = join(here, '..', '..', 'build198x', 'tests', 'fixtures', 'golden', 'image-sprite', 'sinclair-zx-spectrum');

const { default: init, lintImage, LintOptions, encodeSprite, spriteProfile, SpriteOptions, descaleImage, DescaleOptions, buildBasic } = await import(
  join(pkg, 'build198x_web.js')
);
await init({ module_or_path: readFileSync(join(pkg, 'build198x_web_bg.wasm')) });

/** Decodes an 8-bit RGBA, non-interlaced PNG: what the fixtures are. */
function decodePng(path) {
  const bytes = readFileSync(path);
  let at = 8;
  let width = 0;
  let height = 0;
  const data = [];
  while (at < bytes.length) {
    const length = bytes.readUInt32BE(at);
    const type = bytes.toString('latin1', at + 4, at + 8);
    const body = bytes.subarray(at + 8, at + 8 + length);
    if (type === 'IHDR') {
      width = body.readUInt32BE(0);
      height = body.readUInt32BE(4);
      const [depth, colourType, , , interlace] = body.subarray(8, 13);
      if (depth !== 8 || colourType !== 6 || interlace !== 0) {
        throw new Error(`${path}: expected 8-bit RGBA without interlacing`);
      }
    } else if (type === 'IDAT') {
      data.push(body);
    }
    at += 12 + length;
  }
  const raw = inflateSync(Buffer.concat(data));
  const stride = width * 4;
  const rgba = new Uint8Array(width * height * 4);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)];
    const line = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    for (let x = 0; x < stride; x++) {
      const left = x >= 4 ? rgba[y * stride + x - 4] : 0;
      const up = y > 0 ? rgba[(y - 1) * stride + x] : 0;
      const upLeft = x >= 4 && y > 0 ? rgba[(y - 1) * stride + x - 4] : 0;
      let predict = 0;
      if (filter === 1) predict = left;
      else if (filter === 2) predict = up;
      else if (filter === 3) predict = (left + up) >> 1;
      else if (filter === 4) {
        const p = left + up - upLeft;
        const [pa, pb, pc] = [Math.abs(p - left), Math.abs(p - up), Math.abs(p - upLeft)];
        predict = pa <= pb && pa <= pc ? left : pb <= pc ? up : upLeft;
      } else if (filter !== 0) throw new Error(`${path}: unknown PNG filter ${filter}`);
      rgba[y * stride + x] = (line[x] + predict) & 0xff;
    }
  }
  return { width, height, rgba };
}

const { machine, cases } = JSON.parse(readFileSync(join(fixtures, 'cases.json'), 'utf8'));
let failures = 0;
for (const { image, mask, rules } of cases) {
  const sprite = decodePng(join(fixtures, image));
  const options = new LintOptions();
  if (mask) {
    const m = decodePng(join(fixtures, mask));
    options.setMask(m.rgba, m.width, m.height);
  }
  const findings = JSON.parse(lintImage(machine, sprite.rgba, sprite.width, sprite.height, options));
  options.free();
  const found = [...new Set(findings.map((f) => f.rule))];
  const ok = JSON.stringify(found) === JSON.stringify(rules);
  if (!ok) failures++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${image}${mask ? ` with ${mask}` : ''}: ${JSON.stringify(found)}${ok ? '' : `, expected ${JSON.stringify(rules)}`}`);
}

// A bad buffer throws rather than returning findings.
let threw = false;
try {
  lintImage(machine, new Uint8Array(10), 8, 8, new LintOptions());
} catch {
  threw = true;
}
if (!threw) {
  failures++;
  console.log('FAIL a short buffer did not throw');
}

// The sprite encoder writes the bytes the CLI writes.
const check = (ok, what) => {
  if (!ok) failures++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
};
const same = (bytes, file) => JSON.stringify(bytes) === JSON.stringify([...readFileSync(join(goldens, file))]);
{
  const art = decodePng(join(fixtures, 'reference.png'));
  const mask = decodePng(join(fixtures, 'reference-mask.png'));
  const options = new SpriteOptions();
  options.setMask(mask.rgba, mask.width, mask.height);
  const sprite = JSON.parse(encodeSprite(machine, art.rgba, art.width, art.height, options));
  options.free();
  const [frame] = sprite.frames ?? [];
  check(sprite.findings.length === 0 && sprite.frames.length === 1, 'reference.png encodes as one frame');
  check(frame && same(frame.bitmap, 'reference.bin'), 'bitmap matches reference.bin');
  check(frame && same(frame.mask, 'reference.mask.bin'), 'mask matches reference.mask.bin');
  check(frame && same(frame.attributes, 'reference.attr.bin'), 'attributes match reference.attr.bin');

  const clash = decodePng(join(fixtures, 'wrong-clash.png'));
  const refused = JSON.parse(encodeSprite(machine, clash.rgba, clash.width, clash.height, new SpriteOptions()));
  check(!refused.frames && refused.findings.some((f) => f.rule === 'cell-colours'), 'wrong-clash.png is refused with cell-colours');

  const profile = JSON.parse(spriteProfile(machine));
  check(
    profile.name === 'software-masked' && profile.palette.colours.length === 16 && profile.see_through === false,
    'spriteProfile describes the software masked sprite'
  );
}

// An enlarged jar comes back as the reference's pixels; a noisy one is
// refused unless the most common colour is asked for.
{
  const art = decodePng(join(fixtures, 'reference.png'));
  const big = decodePng(join(descaleFixtures, 'reference-4x.png'));
  const result = JSON.parse(descaleImage(big.rgba, big.width, big.height, new DescaleOptions()));
  check(
    result.width === 16 && JSON.stringify(result.scale) === '[4,4]' && JSON.stringify(result.rgba) === JSON.stringify([...art.rgba]),
    'reference-4x.png descales to reference.png'
  );

  const noisy = decodePng(join(descaleFixtures, 'reference-4x-noisy.png'));
  const options = new DescaleOptions();
  options.setSize(16, 16);
  const refused = JSON.parse(descaleImage(noisy.rgba, noisy.width, noisy.height, options));
  check(refused.refused === 'mixed' && refused.blocks === 3, 'reference-4x-noisy.png is refused with three mixed blocks');
  options.setMostCommon();
  const kept = JSON.parse(descaleImage(noisy.rgba, noisy.width, noisy.height, options));
  options.free();
  check(
    kept.mixed_blocks === 3 && JSON.stringify(kept.rgba) === JSON.stringify([...art.rgba]),
    'reference-4x-noisy.png with the most common colour descales to reference.png'
  );
}

// A listing becomes the program its machine stores, with what the lint says
// about it beside it. One that can't be stored has only the line to look at.
{
  const build = (id, source) => JSON.parse(buildBasic(id, source, 'test', false));
  const stored = {
    'acorn-bbc-micro': ['   10 END\n', [13, 0, 10, 6, 32, 224, 13, 255], 'uef'],
    'amstrad-cpc': ['10 CLS\n', [6, 0, 10, 0, 138, 0, 0, 0], 'cdt'],
    'commodore-c64': ['10 END\n', [7, 8, 10, 0, 128, 0, 0, 0], 'prg'],
    'commodore-vic-20': ['10 END\n', [7, 16, 10, 0, 128, 0, 0, 0], 'prg'],
    'sinclair-zx-spectrum': ['  10 STOP\n', [0, 10, 2, 0, 226, 13], 'tap'],
  };
  for (const [id, [source, program, extension]] of Object.entries(stored)) {
    const built = build(id, source);
    check(
      JSON.stringify(built.program) === JSON.stringify(program) && built.extension === extension && built.file.length > program.length,
      `${id} builds its stored program and a .${extension}`
    );
  }
  const gap = build('acorn-bbc-micro', '   10 PROC train\n');
  check(gap.program && gap.findings[0]?.rule === 'proc-name-gap' && gap.findings[0].line === 1, 'a space after PROC is found, and the program still stored');
  const refused = build('acorn-bbc-micro', 'PRINT\n');
  check(!refused.program && refused.findings[0]?.rule === 'unreadable', 'a line with no number is refused');
}

if (cases.length === 0) {
  console.log('FAIL cases.json lists no cases');
  failures++;
}
console.log(`${cases.length} cases, ${failures} failures`);
process.exit(failures === 0 ? 0 : 1);
