import { Section, spacedAges, spacedReleases, weights } from "./section.js";

// The colors of the geologic time scale (CGMW), youngest first: Quaternary
// down to Ordovician. The same list as in src/term.rs.
const COLORS = [
  [249, 249, 127],
  [255, 230, 25],
  [253, 154, 82],
  [127, 198, 78],
  [52, 178, 201],
  [129, 43, 146],
  [240, 64, 40],
  [103, 165, 153],
  [203, 140, 55],
  [179, 225, 182],
  [0, 146, 112],
];
const INK = [29, 43, 54];
const PAPER = [219, 230, 234];
const BASEMENT = [176, 190, 197];

/** Room for part names under the ground and release names beside it. */
const FOOT = 28;
const TILE = 96;
/** Darkness steps of a pattern pixel, then the edges of a bed and of an age. */
const LEVELS = 8;
const BED_EDGE = 8;
const AGE_EDGE = 9;
const SHADES = 10;
const GRAINS = 3;

const $ = (id) => document.getElementById(id);
const calm = matchMedia("(prefers-reduced-motion: reduce)");
const count = new Intl.NumberFormat("en-US");
const dates = new Intl.DateTimeFormat("en-GB", {
  day: "numeric",
  month: "short",
  year: "numeric",
  timeZone: "UTC",
});
const day = (time) => dates.format(new Date(time * 1000));
const lines = (n) => `${count.format(n)} ${n === 1 ? "line" : "lines"}`;

/** The marks geologists fill each kind of rock with, one per age. */
const PATTERNS = [
  function sandstone(c) {
    for (let i = 0; i < 26; i++) dot(c, (i * 37) % TILE, (i * 61) % TILE, 0.9);
  },
  function shale(c) {
    for (let y = 4; y < TILE; y += 8)
      for (let x = (y * 3) % 24; x < TILE + 24; x += 24) line(c, x, y, x + 13, y);
  },
  function limestone(c) {
    for (let y = 0; y < TILE; y += 12) {
      line(c, 0, y + 0.5, TILE, y + 0.5);
      for (let x = (y / 12) % 2 ? 0 : 12; x < TILE; x += 24) line(c, x + 0.5, y, x + 0.5, y + 12);
    }
  },
  function conglomerate(c) {
    for (let i = 0; i < 11; i++) {
      const r = 2 + (i % 3) * 1.3;
      ring(c, (i * 41) % TILE, (i * 67) % TILE, r * 1.5, r);
    }
  },
  function siltstone(c) {
    for (let y = 5; y < TILE; y += 12)
      for (let x = (y * 5) % 32; x < TILE + 32; x += 32) {
        line(c, x, y, x + 9, y);
        dot(c, x + 16, y, 1);
        dot(c, x + 23, y, 1);
      }
  },
  function granite(c) {
    for (let i = 0; i < 14; i++) {
      const [x, y] = [(i * 41) % TILE, (i * 59) % TILE];
      line(c, x - 3, y, x + 3, y);
      line(c, x, y - 3, x, y + 3);
    }
  },
  function lava(c) {
    for (let i = 0; i < 16; i++) {
      const [x, y] = [(i * 43) % TILE, (i * 61) % TILE];
      line(c, x - 3, y - 3, x, y + 2);
      line(c, x, y + 2, x + 3, y - 3);
    }
  },
  function dolomite(c) {
    for (let y = 0; y < TILE; y += 12) {
      line(c, 0, y + 0.5, TILE, y + 0.5);
      for (let x = (y / 12) % 2 ? 0 : 12; x < TILE; x += 24) line(c, x + 4, y, x, y + 12);
    }
  },
  function gneiss(c) {
    for (let y = 6; y < TILE; y += 12) {
      c.beginPath();
      for (let x = 0; x <= TILE; x += 2) c.lineTo(x, y + 2 * Math.sin((x / TILE) * Math.PI * 6 + y));
      c.stroke();
    }
  },
  function chalk(c) {
    for (let y = 8; y < TILE; y += 16)
      for (let x = (y * 2) % 32; x < TILE + 32; x += 32) line(c, x, y - 3, x, y + 3);
  },
  function chert(c) {
    for (let i = 0; i < 12; i++) {
      const [x, y] = [(i * 47) % TILE, (i * 67) % TILE];
      line(c, x - 3, y + 2, x + 3, y + 2);
      line(c, x - 3, y + 2, x, y - 3);
      line(c, x, y - 3, x + 3, y + 2);
    }
  },
];

function dot(c, x, y, r) {
  c.beginPath();
  c.arc(x, y, r, 0, 7);
  c.fill();
}

function ring(c, x, y, rx, ry) {
  c.beginPath();
  c.ellipse(x, y, rx, ry, 0.2, 0, 7);
  c.stroke();
}

function line(c, x0, y0, x1, y1) {
  c.beginPath();
  c.moveTo(x0, y0);
  c.lineTo(x1, y1);
  c.stroke();
}

/** A pattern as darkness levels, `scale` device pixels to a CSS pixel. */
function tile(pattern, scale) {
  const size = Math.round(TILE * scale);
  const canvas = new OffscreenCanvas(size, size);
  const c = canvas.getContext("2d", { willReadFrequently: true });
  c.scale(scale, scale);
  c.lineWidth = 1;
  // Drawn nine times over, so that a mark cut by one edge goes on at the other.
  for (const dx of [-TILE, 0, TILE])
    for (const dy of [-TILE, 0, TILE]) {
      c.save();
      c.translate(dx, dy);
      pattern(c);
      c.restore();
    }
  const { data } = c.getImageData(0, 0, size, size);
  const levels = new Uint8Array(size * size);
  for (let i = 0; i < levels.length; i++)
    levels[i] = Math.min(LEVELS - 1, Math.round((data[i * 4 + 3] / 255) * (LEVELS - 1)));
  return { size, levels };
}

const tiles = new Map();
function tilesAt(scale) {
  if (!tiles.has(scale)) tiles.set(scale, PATTERNS.map((p) => tile(p, scale)));
  return tiles.get(scale);
}

const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
const packed = ([r, g, b]) => (255 << 24) | (b << 16) | (g << 8) | r;

class Drawing {
  constructor(section) {
    this.section = section;
    this.rock = $("rock");
    this.marks = $("marks");
    this.toScale = false;
    /** Tells the beds that keep their color. */
    this.focus = null;
    this.picked = null;
    /** The color and pattern of each bed: the newest age has the first. */
    const newest = section.data.ages.length - 1;
    this.lookOf = section.ageOf.map((age) => (newest - age) % COLORS.length);
    this.gaps = section.unconformities();
    this.fossils = section.fossils();
    this.rescale();
    this.recolor();
  }

  rescale() {
    this.scale = this.toScale ? (n) => n : Math.sqrt;
    this.peaks = this.section.peaks(this.scale);
    this.tallest = Math.max(...this.peaks);
    this.look(this.whole());
  }

  /**
   * The window that shows everything, in the units the beds are scaled to:
   * the ground at its highest, with sky for the title where the title is.
   */
  whole() {
    const low = -0.045 * this.tallest;
    let high = this.tallest * 1.12;
    if (this.width) {
      const title = document.querySelector("header").getBoundingClientRect();
      const ground = this.marks.getBoundingClientRect();
      const [right, bottom] = [title.right - ground.left + 16, title.bottom - ground.top + 16];
      const room = Math.max(0.35, 1 - bottom / this.floorY);
      const width = this.width - this.margin;
      for (let x = 0; x <= Math.min(right, width); x += 8) {
        const [a, wa, b, wb] = weights(x / width, this.section.parts);
        const peak = this.peaks[a] * wa + this.peaks[b] * wb;
        high = Math.max(high, low + (peak - low) / room);
      }
    }
    return { low, high };
  }

  /** Looks at a window, or at everything if it is about as large as that. */
  look(view) {
    const whole = this.whole();
    this.zoomed = view.high - view.low < (whole.high - whole.low) * 0.98;
    this.view = this.zoomed ? view : whole;
  }

  recolor() {
    const beds = this.section.beds.length;
    this.colors = new Uint32Array(beds * SHADES * GRAINS);
    for (let bed = 0; bed < beds; bed++) {
      const dim = [1, 0.93, 0.97, 0.89][bed % 4];
      let base = COLORS[this.lookOf[bed]].map((v) => v * dim);
      if (this.focus && !this.focus(bed)) base = mix(base, PAPER, 0.72);
      // Marks have to show on the dark rocks too.
      const dark = base[0] * 0.3 + base[1] * 0.59 + base[2] * 0.11 < 105;
      const mark = dark ? [255, 255, 255] : INK;
      for (let grain = 0; grain < GRAINS; grain++) {
        const body = base.map((v) => Math.min(255, v * (0.975 + grain * 0.02)));
        for (let shade = 0; shade < SHADES; shade++) {
          const t =
            shade < LEVELS
              ? (shade / (LEVELS - 1)) * (dark ? 0.5 : 0.42)
              : shade === BED_EDGE
                ? 0.22
                : 0.7;
          const color = mix(body, shade < LEVELS ? mark : INK, t);
          this.colors[(bed * GRAINS + grain) * SHADES + shade] = packed(color);
        }
      }
    }
  }

  resize() {
    const box = this.marks.getBoundingClientRect();
    this.width = box.width;
    this.height = box.height;
    this.margin = box.width < 640 ? 46 : 64;
    this.floorY = box.height - FOOT;
    const ratio = Math.min(devicePixelRatio || 1, 3);
    this.marks.width = Math.round(box.width * ratio);
    this.marks.height = Math.round(box.height * ratio);
    this.ratio = ratio;
  }

  y(units) {
    const { low, high } = this.view;
    return this.floorY * (1 - (units - low) / (high - low));
  }

  units(y) {
    const { low, high } = this.view;
    return low + (1 - y / this.floorY) * (high - low);
  }

  /** The old ground the first commit fell on. It only gives the beds a shape. */
  bedrock(x) {
    return this.tallest * 0.014 * (Math.sin(x * 7.3 + 1) + 0.6 * Math.sin(x * 17 + 4));
  }

  /**
   * Walks the stack at `x` (0 to 1) from the bottom, calling
   * `visit(bed, base, top)` for every bed that is there.
   */
  stack(x, visit) {
    const { lines: left, parts, at } = this.section;
    const [a, wa, b, wb] = weights(x, parts);
    // Beds swell and thin on the slopes between parts. In the middle of a
    // part, where the numbers are its own, they do not.
    const sway = 0.5 * Math.min(wa, wb);
    let units = this.bedrock(x);
    for (let bed = 0; bed < at; bed++) {
      const row = bed * parts;
      let thick = this.scale(left[row + a]) * wa;
      if (wb) thick += this.scale(left[row + b]) * wb;
      if (thick <= 0) continue;
      if (sway) thick *= 1 + sway * Math.sin(x * 23 + bed * 2.4);
      const top = units + thick;
      visit(bed, units, top);
      units = top;
    }
    return units;
  }

  /** `quick` draws at one pixel to a CSS pixel, for when things move. */
  draw(quick) {
    this.drawRock(quick ? 1 : Math.min(this.ratio, 2));
    this.drawMarks();
  }

  drawRock(ratio) {
    const w = Math.round((this.width - this.margin) * ratio);
    const full = Math.round(this.width * ratio);
    const h = Math.round(this.height * ratio);
    const bottom = Math.round(this.floorY * ratio);
    const canvas = this.rock;
    if (canvas.width !== full || canvas.height !== h) {
      canvas.width = full;
      canvas.height = h;
      this.image = null;
    }
    const c = canvas.getContext("2d");
    this.image ??= c.createImageData(w, h);
    const pixels = new Uint32Array(this.image.data.buffer);
    pixels.fill(0);
    const rock = tilesAt(ratio);
    const deep = tilesAt(ratio)[5];
    const deepColors = [0, 0.35].map((t) => packed(mix(BASEMENT, INK, t)));
    const { colors, lookOf } = this;
    const { ageOf } = this.section;
    this.surface = new Float32Array(w);

    for (let x = 0; x < w; x++) {
      const at = (x + 0.5) / w;
      const clampY = (units) =>
        Math.max(0, Math.min(bottom, Math.round(this.y(units) * ratio)));
      const floor = clampY(this.bedrock(at));
      for (let y = floor; y < bottom; y++) {
        const level = deep.levels[(y % deep.size) * deep.size + (x % deep.size)];
        pixels[y * w + x] = deepColors[level > 3 ? 1 : 0];
      }
      let ageBase = floor;
      let lastAge = -1;
      const top = this.stack(at, (bed, baseUnits, topUnits) => {
        const from = clampY(topUnits);
        const to = clampY(baseUnits);
        if (ageOf[bed] !== lastAge) {
          lastAge = ageOf[bed];
          ageBase = Math.round(this.y(baseUnits) * ratio);
          if (to < bottom && to > 0 && from < to) {
            pixels[to * w + x] = colors[bed * GRAINS * SHADES + AGE_EDGE];
          }
        }
        if (from >= to) return;
        const { size, levels } = rock[lookOf[bed]];
        const column = x % size;
        const edged = to - from >= 5 * ratio;
        for (let y = from; y < to; y++) {
          // The pattern hangs on the age's base, so it bends with the beds.
          const depth = (((y - ageBase) % size) + size) % size;
          const grain = ((x * 7919 + y * 104729) >>> 4) % GRAINS;
          const shade = edged && y === from ? BED_EDGE : levels[depth * size + column];
          pixels[y * w + x] = colors[(bed * GRAINS + grain) * SHADES + shade];
        }
      });
      this.surface[x] = this.y(top);
    }
    c.clearRect(0, 0, full, h);
    c.putImageData(this.image, 0, 0);
  }

  /** The tops of some beds across the section, as points 4 pixels apart. */
  curves(beds) {
    const right = this.width - this.margin;
    const wanted = [...new Set(beds)].sort((a, b) => a - b);
    const curves = new Map(wanted.map((bed) => [bed, []]));
    for (let px = 0; px <= right; px += 4) {
      let units = this.bedrock(px / right);
      let next = 0;
      // A wanted bed that is gone here lies on top of the last one that is not.
      const passed = (bed) => {
        while (next < wanted.length && wanted[next] < bed)
          curves.get(wanted[next++]).push([px, this.y(units)]);
      };
      this.stack(px / right, (bed, base, top) => {
        passed(bed);
        units = top;
      });
      passed(Infinity);
    }
    return curves;
  }

  drawMarks() {
    const c = this.marks.getContext("2d");
    c.setTransform(this.ratio, 0, 0, this.ratio, 0, 0);
    c.clearRect(0, 0, this.width, this.height);
    const right = this.width - this.margin;
    const ink = `rgb(${INK})`;
    const { section } = this;

    // The ground, as it is now.
    c.save();
    c.beginPath();
    c.rect(0, 0, this.width, this.floorY);
    c.clip();
    c.strokeStyle = ink;
    c.lineWidth = 2;
    c.lineJoin = "round";
    c.beginPath();
    const step = right / this.surface.length;
    this.surface.forEach((y, i) => c.lineTo(i * step, y));
    c.stroke();

    const releases = this.releasesToLabel();
    const gaps = this.gaps.filter((gap) => gap.bed < section.at).map((gap) => gap.bed - 1);
    const curves = this.curves([...gaps, ...releases.map((r) => r.bed)]);
    c.lineWidth = 1.8;
    for (const bed of gaps) {
      c.beginPath();
      for (const [x, y] of curves.get(bed)) c.lineTo(x, y + 2.2 * Math.sin(x / 5));
      c.stroke();
    }
    this.drawReleases(c, right, ink, releases, curves);
    if (this.picked !== null) this.drawPicked(c, right, ink);
    this.placed = this.drawFossils(c, right, ink);
    c.restore();
    this.drawParts(c, right, ink);
  }

  /** Outlines the picked bed where it exists, since it can be a hair thick. */
  drawPicked(c, right, ink) {
    const runs = [];
    let run = null;
    for (let px = 0; px <= right; px += 3) {
      let found = null;
      this.stack(px / right, (bed, base, top) => {
        if (bed === this.picked) found = [px, this.y(top), this.y(base)];
      });
      // Under a fifth of a pixel it is only the tail of the slope.
      if (found && found[2] - found[1] > 0.2) {
        if (!run) runs.push((run = []));
        run.push(found);
      } else run = null;
    }
    for (const [width, color] of [
      [6, "#fff"],
      [2.5, ink],
    ]) {
      c.strokeStyle = color;
      c.lineWidth = width;
      for (const points of runs) {
        c.beginPath();
        for (const [x, top] of points) c.lineTo(x, top);
        for (const [x, , base] of points.toReversed()) c.lineTo(x, base);
        c.closePath();
        c.stroke();
      }
    }
    // The bed's own color again, over the inner half of the outline.
    c.fillStyle = `rgb(${COLORS[this.lookOf[this.picked]]})`;
    for (const points of runs) {
      c.beginPath();
      for (const [x, top] of points) c.lineTo(x, top);
      for (const [x, , base] of points.toReversed()) c.lineTo(x, base);
      c.fill();
    }
  }

  releasesToLabel() {
    const { section } = this;
    const edge = new Map();
    this.stack(1, (bed, _, top) => edge.set(bed, this.y(top)));
    let last = null;
    const edgeY = section.beds.map((_, bed) => {
      last = edge.get(bed) ?? last ?? this.y(this.bedrock(1));
      return last;
    });
    return spacedReleases(
      section.data.releases,
      (bed) => {
        const y = edgeY[bed];
        return bed < section.at && y > 8 && y < this.floorY - 4 ? y : null;
      },
      15,
    );
  }

  drawReleases(c, right, ink, releases, curves) {
    c.font = `500 12px Archivo, sans-serif`;
    c.fontStretch = "condensed";
    c.textBaseline = "middle";
    c.textAlign = "left";
    c.fillStyle = ink;
    c.lineWidth = 1;
    for (const release of releases) {
      c.globalAlpha = 0.75;
      c.setLineDash([1.5, 3.5]);
      c.beginPath();
      for (const [x, y] of curves.get(release.bed)) c.lineTo(x, y);
      c.lineTo(right + 5, release.y);
      c.stroke();
      c.globalAlpha = 1;
      c.fillText(release.version, right + 9, release.y);
    }
    c.setLineDash([]);
    c.fontStretch = "normal";
  }

  drawFossils(c, right, ink) {
    const { section } = this;
    const placed = [];
    for (const fossil of this.fossils) {
      if (fossil.bed >= section.at) continue;
      // Spread over the flat middle of its part, the same way every time.
      const spread = (((fossil.bed * 13 + fossil.part * 7) % 10) / 10 - 0.45) * 0.55;
      const x = (fossil.part + 0.5 + spread) / section.parts;
      let y = null;
      this.stack(x, (bed, base, top) => {
        if (bed === fossil.bed) y = this.y((base + top) / 2);
      });
      const px = x * right;
      if (y === null || y < 12 || y > this.floorY - 10 || px < 12) continue;
      if (placed.some((p) => Math.hypot(p.x - px, p.y - y) < 26)) continue;
      placed.push({ x: px, y, fossil });
      ammonite(c, px, y, ink);
    }
    return placed;
  }

  drawParts(c, right, ink) {
    const { parts } = this.section.data;
    const slot = right / parts.length;
    c.fillStyle = ink;
    c.textAlign = "center";
    c.textBaseline = "middle";
    c.font = `600 ${slot < 70 ? 11 : 13}px Archivo, sans-serif`;
    c.fontStretch = slot < 70 ? "extra-condensed" : "semi-condensed";
    parts.forEach((part, i) => {
      let name = part;
      if (c.measureText(name).width > slot - 4) name = name.split("/").pop();
      while (name.length > 2 && c.measureText(name).width > slot - 4) name = name.slice(0, -1);
      c.fillText(name, slot * (i + 0.5), this.floorY + FOOT / 2 + 1);
    });
    c.fontStretch = "normal";
  }

  /** What is under a point: a fossil, a bed, or nothing. */
  hit(px, py) {
    const fossil = this.placed?.find((p) => Math.hypot(p.x - px, p.y - py) < 13);
    if (fossil) return { bed: fossil.fossil.bed, fossil: fossil.fossil };
    const right = this.width - this.margin;
    if (px < 0 || px > right || py > this.floorY) return null;
    const units = this.units(py);
    let found = null;
    this.stack(px / right, (bed, base, top) => {
      if (units >= base && units < top) found = bed;
    });
    return found === null ? null : { bed: found };
  }

  /** The window that shows the beds from `first` to `last`. */
  around(first, last) {
    let [low, high] = [Infinity, -Infinity];
    for (let i = 0; i <= 60; i++) {
      this.stack(i / 60, (bed, base, top) => {
        if (bed < first || bed > last) return;
        low = Math.min(low, base);
        high = Math.max(high, top);
      });
    }
    if (low > high) return null;
    const pad = Math.max((high - low) * 0.35, this.tallest * 0.012);
    return { low: low - pad, high: high + pad };
  }
}

function ammonite(c, x, y, ink) {
  c.save();
  c.translate(x, y);
  c.fillStyle = "#fff";
  c.strokeStyle = ink;
  c.lineWidth = 1.2;
  c.beginPath();
  for (let a = 0; a <= 15.2; a += 0.25) {
    const r = 1 * Math.exp(a * 0.142);
    c.lineTo(r * Math.cos(a), r * Math.sin(a));
  }
  const outline = new Path2D();
  outline.arc(0.4, 0, 8.4, 0, 7);
  c.fill(outline);
  c.stroke();
  // Ribs on the outer whorl.
  c.lineWidth = 0.8;
  for (let a = 9.2; a < 15; a += 0.55) {
    const r = Math.exp(a * 0.142);
    line(c, r * 0.68 * Math.cos(a), r * 0.68 * Math.sin(a), r * Math.cos(a), r * Math.sin(a));
  }
  c.restore();
}

class App {
  constructor(data) {
    this.section = new Section(data);
    this.drawing = new Drawing(this.section);
    this.picked = null;
    this.end = this.section.beds.length;
  }

  start() {
    const { data } = this.section;
    document.title = `${data.name} - strata`;
    $("name").textContent = data.name;
    $("about").textContent =
      `${this.section.span()} of history, drawn as layers of rock. Each layer is a commit, and ` +
      `it gets thinner as its code is changed or removed.`;
    $("at").max = this.end;
    this.section.goTo(this.end);
    this.ages = this.section.ages();
    /** What each bed has left today, whatever time is shown. */
    this.today = this.section.beds.map((_, bed) => this.section.left(bed));
    this.listAges();
    this.listGaps();
    this.pick(null);
    this.noteScale();
    this.bind();
    this.resize();
    if (calm.matches) this.show(this.end);
    else this.play(1, 7000);
  }

  resize() {
    this.drawing.resize();
    if (!this.drawing.zoomed) this.drawing.look(this.drawing.whole());
    this.drawing.draw(this.playing);
    this.drawTrack();
  }

  /** Draws fast now and sharply once things have been still for a moment. */
  redraw() {
    if (this.frame) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.drawing.draw(true);
      $("whole").hidden = !this.drawing.zoomed;
      $("marks").parentElement.classList.toggle("zoomed", this.drawing.zoomed);
      clearTimeout(this.settle);
      this.settle = setTimeout(() => this.drawing.draw(false), 140);
    });
  }

  show(at) {
    this.section.goTo(at);
    const bed = this.section.beds[this.section.at - 1];
    $("at").value = this.section.at;
    $("at").setAttribute("aria-valuetext", `${day(bed.time)}, ${bed.subject}`);
    $("now-date").textContent = day(bed.time);
    $("now-lines").textContent = lines(this.section.totals[this.section.at]);
    $("now-subject").textContent = bed.subject;
    this.drawTrack();
    this.redraw();
  }

  play(from, duration) {
    this.stop();
    this.playing = true;
    $("play").classList.add("playing");
    $("play").setAttribute("aria-label", "Pause");
    const began = performance.now();
    const step = (now) => {
      if (!this.playing) return;
      const t = Math.min(1, (now - began) / duration);
      this.show(Math.max(1, from + (this.end - from) * t));
      if (t < 1) requestAnimationFrame(step);
      else this.stop();
    };
    requestAnimationFrame(step);
  }

  stop() {
    this.playing = false;
    $("play").classList.remove("playing");
    $("play").setAttribute("aria-label", "Play");
  }

  zoomTo(view) {
    const from = this.drawing.view;
    const began = performance.now();
    const token = (this.zooming = {});
    const step = (now) => {
      if (this.zooming !== token) return;
      const t = calm.matches ? 1 : Math.min(1, (now - began) / 550);
      const ease = 1 - (1 - t) ** 3;
      this.drawing.look({
        low: from.low + (view.low - from.low) * ease,
        high: from.high + (view.high - from.high) * ease,
      });
      this.redraw();
      if (t < 1) requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  }

  /** Zooms by `factor`, keeping what is at height `y` in place. */
  zoomBy(factor, y) {
    this.zooming = null;
    const whole = this.drawing.whole();
    const { low, high } = this.drawing.view;
    const most = whole.high - whole.low;
    const size = Math.min(most, Math.max(most / 250, (high - low) * factor));
    const at = this.drawing.units(y);
    const share = (at - low) / (high - low);
    this.drawing.look(this.keepIn(at - share * size, size));
    this.redraw();
  }

  pan(pixels) {
    this.zooming = null;
    const { low, high } = this.drawing.view;
    const size = high - low;
    this.drawing.look(this.keepIn(low + (pixels / this.drawing.floorY) * size, size));
    this.redraw();
  }

  keepIn(low, size) {
    const whole = this.drawing.whole();
    low = Math.max(whole.low, Math.min(whole.high - size, low));
    return { low, high: low + size };
  }

  setFocus(test) {
    this.drawing.focus = test;
    this.drawing.recolor();
    this.redraw();
  }

  pick(hit) {
    this.picked = hit;
    this.drawing.picked = hit ? hit.bed : null;
    const box = $("picked");
    box.replaceChildren();
    if (!hit) {
      const touch = matchMedia("(pointer: coarse)").matches;
      box.append(
        element("h2", "Look closer"),
        element(
          "p",
          `${touch ? "Tap" : "Click"} a layer to see its commit. The shells are fossils: lines ` +
            `of code that have survived since then. ${touch ? "Pinch" : "Scroll"} to zoom in, or ` +
            "pick an age below.",
        ),
      );
      this.setFocus(null);
      return;
    }
    const { section } = this;
    const bed = section.beds[hit.bed];
    const laid = section.laid[hit.bed];
    const gap = this.drawing.gaps.find((g) => g.bed === hit.bed);
    box.append(element("h2", bed.subject));
    const when = element("p", `${day(bed.time)}, commit `);
    when.className = "when";
    if (section.data.url) {
      const link = element("a", bed.id);
      link.href = `${section.data.url}/commit/${bed.id}`;
      when.append(link);
    } else when.append(bed.id);
    box.append(when);
    if (gap) {
      const share = Math.round(gap.share * 100);
      box.append(element("p", `Removed ${lines(gap.worn)}, ${share}% of the code at the time`));
    }
    // A commit that only removed code has no layer of its own.
    if (laid) box.append(...shareLeft(this.today[hit.bed], laid));

    const finds = section.data.finds.filter((f) => f.bed === hit.bed);
    if (hit.fossil) {
      const at = finds.findIndex((f) => f.path === hit.fossil.path && f.line === hit.fossil.line);
      finds.unshift(...finds.splice(at, 1));
    }
    box.append(...findList(finds.slice(0, 3)));
    this.setFocus((b) => b === hit.bed);
    this.markAge(null);
  }

  listAges() {
    const list = $("ages");
    for (const age of this.ages) {
      const button = element("button");
      button.append(this.swatch(age.first), element("b", age.name));
      const left = element("span", count.format(age.left));
      left.className = "left";
      button.append(left);
      button.dataset.first = age.first;
      button.addEventListener("click", () => this.pickAge(age));
      const item = element("li");
      item.append(button);
      list.append(item);
    }
  }

  pickAge(age) {
    this.stop();
    if (this.section.at <= age.last) this.show(this.end);
    const again = $("ages").querySelector(`[data-first="${age.first}"][aria-pressed="true"]`);
    this.pick(null);
    this.markAge(again ? null : age);
    if (again) {
      this.zoomTo(this.drawing.whole());
      return;
    }
    const beds = age.last - age.first + 1;
    const finds = this.drawing.fossils.filter((f) => f.bed >= age.first && f.bed <= age.last);
    $("picked").replaceChildren(
      element("h2", age.name),
      element("p", `${count.format(beds)} ${beds === 1 ? "commit" : "commits"} on the main branch`),
      ...shareLeft(age.left, age.laid),
      ...findList(finds.slice(0, 3)),
    );
    this.setFocus((bed) => bed >= age.first && bed <= age.last);
    const view = this.drawing.around(age.first, age.last);
    if (view) this.zoomTo(this.keepIn(view.low, view.high - view.low));
    this.reveal();
  }

  /** Scrolls to the details of what was picked. */
  reveal() {
    // On a narrow page the rock is right above them, and as much of it as fits comes along.
    $("picked").scrollIntoView({
      block: innerWidth < 960 ? "end" : "nearest",
      behavior: calm.matches ? "auto" : "smooth",
    });
  }

  markAge(age) {
    for (const button of $("ages").querySelectorAll("button"))
      button.setAttribute("aria-pressed", String(button.dataset.first === String(age?.first)));
  }

  swatch(bed) {
    const canvas = element("canvas");
    [canvas.width, canvas.height] = [84, 48];
    const c = canvas.getContext("2d");
    const image = c.createImageData(84, 48);
    const pixels = new Uint32Array(image.data.buffer);
    const { lookOf } = this.drawing;
    const { size, levels } = tilesAt(2)[lookOf[bed]];
    // A bed drawn in its age's own shade, not one of the dimmed ones.
    const plain = lookOf.findIndex((look, b) => b % 4 === 0 && look === lookOf[bed]);
    const from = (plain < 0 ? bed : plain) * GRAINS * SHADES;
    for (let y = 0; y < 48; y++)
      for (let x = 0; x < 84; x++)
        pixels[y * 84 + x] = this.drawing.colors[from + levels[(y % size) * size + (x % size)]];
    c.putImageData(image, 0, 0);
    return canvas;
  }

  listGaps() {
    const { gaps } = this.drawing;
    $("gaps").hidden = gaps.length === 0;
    for (const gap of [...gaps].sort((a, b) => b.bed - a.bed)) {
      const bed = this.section.beds[gap.bed];
      const button = element("button");
      button.append(
        element("b", bed.subject),
        element("span", `${day(bed.time)}, removed ${lines(gap.worn)} (${Math.round(gap.share * 100)}%)`),
      );
      button.addEventListener("click", () => {
        this.stop();
        this.show(gap.bed + 1);
        this.pick({ bed: gap.bed });
        this.zoomTo(this.drawing.whole());
        this.reveal();
      });
      const item = element("li");
      item.append(button);
      $("gap-list").append(item);
    }
  }

  noteScale() {
    $("scale-note").textContent = this.drawing.toScale
      ? "A layer that is twice as thick has twice as many lines."
      : "Small layers are drawn thicker than they really are, so you can still see the oldest code.";
  }

  drawTrack() {
    const canvas = $("silhouette");
    const box = canvas.getBoundingClientRect();
    const ratio = Math.min(devicePixelRatio || 1, 3);
    const [w, h] = [box.width, box.height];
    if (!w) return;
    if (canvas.width !== Math.round(w * ratio)) {
      canvas.width = Math.round(w * ratio);
      canvas.height = Math.round(h * ratio);
    }
    const c = canvas.getContext("2d");
    c.setTransform(ratio, 0, 0, ratio, 0, 0);
    c.clearRect(0, 0, w, h);
    const { totals, at } = this.section;
    const foot = h - 16;
    const x = (i) => ((i - 1) / Math.max(1, this.end - 1)) * w;
    const most = Math.sqrt(Math.max(...totals));
    const y = (i) => foot - (Math.sqrt(totals[i]) / most) * (foot - 4);
    const area = (last) => {
      c.beginPath();
      c.moveTo(0, foot);
      for (let i = 1; i <= last; i++) c.lineTo(x(i), y(i));
      c.lineTo(x(last), foot);
      c.fill();
    };
    c.fillStyle = "#c9d6db";
    area(this.end);
    c.fillStyle = `rgb(${INK})`;
    area(at);
    c.fillRect(Math.min(w - 2, Math.max(0, x(at) - 1)), 0, 2, foot);
    c.font = "500 12px Archivo, sans-serif";
    c.textBaseline = "bottom";
    const widest = Math.max(...this.ages.map((age) => c.measureText(age.short).width));
    const label = (bed) => Math.min(x(bed + 1), w - widest);
    for (const age of spacedAges(this.ages, label, widest + 10)) c.fillText(age.short, age.x, h);
  }

  bind() {
    const marks = $("marks");
    const tip = $("tip");
    const at = (e) => {
      const box = marks.getBoundingClientRect();
      return [e.clientX - box.left, e.clientY - box.top];
    };
    const pointers = new Map();
    let moved = 0;
    marks.addEventListener("pointerdown", (e) => {
      pointers.set(e.pointerId, at(e));
      if (pointers.size === 1) moved = 0;
      if (this.drawing.zoomed) marks.setPointerCapture(e.pointerId);
    });
    marks.addEventListener("pointermove", (e) => {
      const [x, y] = at(e);
      const before = pointers.get(e.pointerId);
      if (before) {
        if (pointers.size === 2) {
          const [other] = [...pointers].filter(([id]) => id !== e.pointerId).map(([, p]) => p);
          const was = Math.hypot(before[0] - other[0], before[1] - other[1]);
          const is = Math.hypot(x - other[0], y - other[1]);
          this.zoomBy(was / Math.max(1, is), (y + other[1]) / 2);
          moved = 100;
        } else if (this.drawing.zoomed) this.pan(y - before[1]);
        moved += Math.abs(x - before[0]) + Math.abs(y - before[1]);
        pointers.set(e.pointerId, [x, y]);
      }
      const hit = e.pointerType === "mouse" && !this.playing ? this.drawing.hit(x, y) : null;
      tip.hidden = !hit;
      if (hit) {
        const bed = this.section.beds[hit.bed];
        tip.textContent = hit.fossil ? hit.fossil.text : `${day(bed.time)}: ${bed.subject}`;
        const flip = x > this.drawing.width / 2;
        tip.style.left = flip ? "auto" : `${x + 16}px`;
        tip.style.right = flip ? `${this.drawing.width - x + 16}px` : "auto";
        tip.style.top = `${Math.min(y + 14, this.drawing.height - 60)}px`;
      }
    });
    const up = (e) => {
      if (!pointers.delete(e.pointerId) || e.type !== "pointerup" || moved > 6) return;
      this.stop();
      const hit = this.drawing.hit(...at(e));
      this.pick(hit && this.picked?.bed === hit.bed && !hit.fossil ? null : hit);
      this.markAge(null);
      // On a phone the details can be below the screen, and then nothing seems to happen.
      if (this.picked && $("picked").getBoundingClientRect().top > innerHeight - 90) this.reveal();
    };
    marks.addEventListener("pointerup", up);
    marks.addEventListener("pointercancel", up);
    marks.addEventListener("pointerleave", () => (tip.hidden = true));
    marks.addEventListener(
      "wheel",
      (e) => {
        // On a narrow page the same gesture has to scroll down to the panel.
        if (innerWidth < 960 && !this.drawing.zoomed && !e.ctrlKey) return;
        e.preventDefault();
        this.zoomBy(Math.exp(e.deltaY * (e.deltaMode ? 0.05 : 0.0018)), at(e)[1]);
      },
      { passive: false },
    );
    $("whole").addEventListener("click", () => {
      this.markAge(null);
      this.setFocus(this.picked ? (b) => b === this.picked.bed : null);
      this.zoomTo(this.drawing.whole());
    });
    $("play").addEventListener("click", () => {
      if (this.playing) this.stop();
      else {
        const { at: now } = this.section;
        const from = now >= this.end ? 1 : now;
        this.play(from, Math.max(1500, 14000 * (1 - from / this.end)));
      }
    });
    $("at").addEventListener("input", (e) => {
      this.stop();
      this.show(Number(e.target.value));
    });
    $("to-scale").addEventListener("change", (e) => {
      this.drawing.toScale = e.target.checked;
      this.drawing.rescale();
      this.noteScale();
      this.redraw();
    });
    addEventListener("resize", () => this.resize());
    document.fonts?.ready.then(() => this.resize());
  }
}

function element(name, text) {
  const node = document.createElement(name);
  if (text !== undefined) node.textContent = text;
  return node;
}

/** A bar and a sentence for how much of what was laid is still there. */
function shareLeft(left, laid) {
  const share = element("div");
  share.className = "share";
  const bar = element("i");
  bar.style.width = `${Math.min(100, (100 * left) / Math.max(1, laid))}%`;
  share.append(bar);
  return [share, element("p", `${count.format(left)} of ${lines(laid)} still in the code`)];
}

function findList(finds) {
  if (!finds.length) return [];
  const list = element("ul");
  list.className = "finds";
  for (const find of finds) {
    const item = element("li");
    item.append(element("code", find.text), element("span", `${find.path}:${find.line}`));
    list.append(item);
  }
  return [list];
}

/** The data inside the page, or for the hosted one what its site has. */
async function load() {
  const inside = $("data");
  if (inside) return JSON.parse(inside.textContent);
  const site = await import("./site.js");
  return site.load();
}

try {
  const app = new App(await load());
  $("wait").hidden = true;
  $("sheet").hidden = false;
  app.start();
} catch (error) {
  console.error(error);
  $("wait").hidden = true;
  $("trouble").hidden = false;
  if (!$("trouble").hasChildNodes())
    $("trouble").textContent =
      "Something went wrong while loading this page. Reload it to try again, or if you made it " +
      "with the command line tool, run: strata page -o strata.html";
}
