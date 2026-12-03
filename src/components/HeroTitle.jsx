import { useEffect, useRef } from 'react';

const WORD = 'Starlight';
// Braille cells: ⠿ is the drag handle on every Starlight card. Mid-scramble they read as star clusters.
const NOISE = '⠁⠃⠉⠙⠑⠋⠛⠓⠊⠚⠅⠇⠏⠟⠗⠎⠞⠥⠧⠺⠭⠽⠵⠿⠾⠷⠯⠻';
const REST = 320;
const PEAK = 900;
const REDUCED_WEIGHT = 640;

/** Deterministic starfield tile so the sky inside the letters is identical on every load. */
function makeStarfield() {
  let seed = 7;
  const rand = () => {
    seed = (seed * 16807) % 2147483647;
    return (seed - 1) / 2147483646;
  };
  const W = 720;
  const H = 360;
  let dots = '';
  for (let i = 0; i < 150; i += 1) {
    const r = rand() < 0.86 ? 0.5 + rand() * 0.9 : 1.4 + rand() * 1.2;
    const o = (0.35 + rand() * 0.65).toFixed(2);
    dots += `<circle cx="${(rand() * W).toFixed(1)}" cy="${(rand() * H).toFixed(1)}" r="${r.toFixed(2)}" fill="#fff" fill-opacity="${o}"/>`;
  }
  // A few four-point sparkles in the brand's star geometry.
  for (let i = 0; i < 7; i += 1) {
    const x = rand() * W;
    const y = rand() * H;
    const s = 4 + rand() * 6;
    const c = s * 0.18;
    dots += `<path fill="#fff" fill-opacity="0.9" d="M${x} ${y - s} Q${x + c} ${y - c} ${x + s} ${y} Q${x + c} ${y + c} ${x} ${y + s} Q${x - c} ${y + c} ${x - s} ${y} Q${x - c} ${y - c} ${x} ${y - s}Z"/>`;
  }
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${H}">${dots}</svg>`;
  return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
}

const STARFIELD = makeStarfield();

const smooth = (t) => t * t * (3 - 2 * t);

export function HeroTitle() {
  const titleRef = useRef(null);
  const letterRefs = useRef([]);
  const noiseRefs = useRef([]);

  useEffect(() => {
    const title = titleRef.current;
    const hero = title?.closest('.hero');
    if (!title || !hero) return undefined;

    const letters = letterRefs.current;
    const noises = noiseRefs.current;
    const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

    if (reduced) {
      letters.forEach((el) => {
        el.style.fontWeight = REDUCED_WEIGHT;
      });
    }

    const weights = letters.map(() => (reduced ? REDUCED_WEIGHT : PEAK));
    const glow = { x: 0, y: 0, a: 0 };
    let pointer = null; // { x, y } in title coordinates
    let scrambleStart = reduced ? -Infinity : performance.now();
    let lastScramble = scrambleStart;
    let frame = 0;
    let running = false;

    const lockAt = (i) => 220 + i * 95;
    const scrambleEnd = lockAt(letters.length - 1) + 60;

    const measure = () => {
      letters.forEach((el) => {
        el.style.setProperty('--ox', `${el.offsetLeft}px`);
        el.style.setProperty('--oy', `${el.offsetTop}px`);
      });
    };

    const tick = (now) => {
      frame = 0;
      let busy = false;
      const elapsed = now - scrambleStart;
      const scrambling = elapsed < scrambleEnd;

      // 1. Scramble: each letter cycles star glyphs until its lock time, left to right.
      letters.forEach((el, i) => {
        const locked = elapsed >= lockAt(i);
        if (scrambling && !locked) {
          if (Math.floor(now / 55) !== Number(noises[i].dataset.t)) {
            noises[i].dataset.t = String(Math.floor(now / 55));
            noises[i].textContent = NOISE[Math.floor(Math.random() * NOISE.length)];
          }
          el.dataset.scrambling = 'true';
        } else if (el.dataset.scrambling) {
          delete el.dataset.scrambling;
          noises[i].textContent = '';
        }
      });
      if (scrambling) busy = true;

      // 2. Weight: the pointer is a light source; letters near it gain weight.
      if (!reduced) {
        const h = title.offsetHeight;
        const reach = h * 1.35;
        letters.forEach((el, i) => {
          const locked = elapsed >= lockAt(i);
          let target = REST;
          if (!locked) {
            target = PEAK;
          } else if (pointer) {
            const cx = el.offsetLeft + el.offsetWidth / 2;
            const cy = el.offsetTop + el.offsetHeight / 2;
            const d = Math.hypot((pointer.x - cx) * 1, (pointer.y - cy) * 0.7);
            target = REST + (PEAK - REST) * smooth(Math.max(0, 1 - d / reach));
          }
          const next = weights[i] + (target - weights[i]) * 0.16;
          weights[i] = Math.abs(target - next) < 0.5 ? target : next;
          if (weights[i] !== target) busy = true;
          el.style.fontWeight = weights[i].toFixed(1);
        });
      }

      // 3. Glow inside the mask follows the pointer with a little lag.
      const gx = pointer ? pointer.x : glow.x;
      const gy = pointer ? pointer.y : glow.y;
      const ga = pointer ? 1 : 0;
      glow.x += (gx - glow.x) * 0.14;
      glow.y += (gy - glow.y) * 0.14;
      glow.a += (ga - glow.a) * 0.08;
      if (Math.abs(gx - glow.x) > 0.5 || Math.abs(gy - glow.y) > 0.5 || Math.abs(ga - glow.a) > 0.01) {
        busy = true;
      }
      title.style.setProperty('--mx', `${glow.x.toFixed(1)}px`);
      title.style.setProperty('--my', `${glow.y.toFixed(1)}px`);
      title.style.setProperty('--glow', glow.a.toFixed(3));

      measure();
      if (busy) start();
      else running = false;
    };

    function start() {
      running = true;
      if (!frame) frame = requestAnimationFrame(tick);
    }

    const onMove = (event) => {
      const heroRect = hero.getBoundingClientRect();
      if (event.clientY < heroRect.top || event.clientY > heroRect.bottom) {
        if (pointer) {
          pointer = null;
          hero.style.setProperty('--light', '0');
          start();
        }
        return;
      }
      const rect = title.getBoundingClientRect();
      if (!pointer) {
        glow.x = event.clientX - rect.left;
        glow.y = event.clientY - rect.top;
      }
      pointer = { x: event.clientX - rect.left, y: event.clientY - rect.top };
      hero.style.setProperty('--px', `${event.clientX - heroRect.left}px`);
      hero.style.setProperty('--py', `${event.clientY - heroRect.top}px`);
      hero.style.setProperty('--light', '1');
      start();
    };

    const onLeave = () => {
      pointer = null;
      hero.style.setProperty('--light', '0');
      start();
    };

    const onEnter = () => {
      const now = performance.now();
      if (reduced || now - lastScramble < 5000) return;
      scrambleStart = now;
      lastScramble = now;
      start();
    };

    const ro = new ResizeObserver(() => {
      measure();
      title.style.setProperty('--glow-r', `${Math.round(title.offsetHeight * 0.95)}px`);
    });
    ro.observe(title);

    if (!reduced) {
      window.addEventListener('pointermove', onMove, { passive: true });
      document.documentElement.addEventListener('pointerleave', onLeave);
      title.addEventListener('pointerenter', onEnter);
    }
    let alive = true;
    // `fonts.ready` may resolve after unmount: only measure while mounted.
    document.fonts?.ready.then(() => {
      if (alive) measure();
    });
    measure();
    start();

    return () => {
      alive = false;
      cancelAnimationFrame(frame);
      ro.disconnect();
      window.removeEventListener('pointermove', onMove);
      document.documentElement.removeEventListener('pointerleave', onLeave);
      title.removeEventListener('pointerenter', onEnter);
      running = false;
    };
  }, []);

  return (
    <h1 ref={titleRef} className="hero-title" style={{ '--stars': STARFIELD }}>
      <span className="visually-hidden">Starlight</span>
      <span className="hero-title-word" aria-hidden="true">
        {WORD.split('').map((ch, i) => (
          <span
            key={i}
            ref={(el) => {
              letterRefs.current[i] = el;
            }}
            className="hero-letter"
            data-scrambling="true"
          >
            <span className="hero-glyph sky">{ch}</span>
            <span
              ref={(el) => {
                noiseRefs.current[i] = el;
              }}
              className="hero-noise sky"
            >
              {NOISE[(i * 7) % NOISE.length]}
            </span>
          </span>
        ))}
      </span>
    </h1>
  );
}
