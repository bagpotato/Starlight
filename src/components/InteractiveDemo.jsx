import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from 'react';
import {
  ArrowLeftRight,
  Check,
  CheckCircle2,
  Circle,
  Lock,
  Maximize2,
  Minimize2,
  Pause,
  Pencil,
  Play,
  Search,
  Sparkles,
} from 'lucide-react';
import { DEMO_SPACES } from '../data/starlightData';
import { STAR_VIDS, getStarVidById } from '../garden/starVids';
import { GardenBackground } from './GardenBackground';
import {
  BEAD_LIFT,
  BEAD_R,
  DOCK_TOP,
  SPRING_DAMP,
  SPRING_STIFF,
  clampBeadX,
  computeBarPath,
  computeShoulders,
  findNearestIndex,
} from '../utils/dockGeometry';
import { BrandMark } from './BrandMark';
import './InteractiveDemo.css';

function DockSvgIcon({ icon }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.8}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {icon === 'home' && (
        <>
          <path d="M3 10.5 12 3l9 7.5" />
          <path d="M5 9.5V20h14V9.5" />
          <path d="M10 20v-6h4v6" />
        </>
      )}
      {icon === 'work' && (
        <>
          <rect x="3" y="7" width="18" height="13" rx="2.5" />
          <path d="M9 7V5.5A1.5 1.5 0 0 1 10.5 4h3A1.5 1.5 0 0 1 15 5.5V7" />
          <path d="M3 12.5h18" />
        </>
      )}
      {icon === 'study' && (
        <>
          <path d="M4 5.5A1.5 1.5 0 0 1 5.5 4H11v16H5.5A1.5 1.5 0 0 1 4 18.5z" />
          <path d="M20 5.5A1.5 1.5 0 0 0 18.5 4H13v16h5.5a1.5 1.5 0 0 0 1.5-1.5z" />
        </>
      )}
      {icon === 'play' && (
        <>
          <circle cx="12" cy="12" r="9" />
          <path d="M10 8.5v7l6-3.5z" />
        </>
      )}
      {icon === 'lock' && (
        <>
          <rect x="5" y="10.5" width="14" height="10" rx="2.5" />
          <path d="M8 10.5V8a4 4 0 0 1 8 0v2.5" />
        </>
      )}
    </svg>
  );
}

function DemoClockBody({ zone }) {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const t = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(t);
  }, []);
  const hm = now.toLocaleTimeString('en-US', { hour: '2-digit', minute: '2-digit', hour12: false });
  const sec = now.toLocaleTimeString('en-US', { second: '2-digit' }).padStart(2, '0');
  const date = now.toLocaleDateString('en-US', { weekday: 'long', month: 'long', day: 'numeric' });
  return (
    <div className="sl-demo-clock">
      <div className="sl-demo-clock-time tnum">
        <span>{hm}</span>
        <span className="sl-demo-clock-sec">:{sec}</span>
      </div>
      <div className="sl-demo-card-domain">{date} · {zone}</div>
    </div>
  );
}

function DemoCardBody({ card, accent, onToggleTask }) {
  if (card.kind === 'clock') {
    return <DemoClockBody zone={card.zone} />;
  }

  if (card.kind === 'notes') {
    return (
      <pre className="sl-demo-notes-pre">{card.text}</pre>
    );
  }

  if (card.kind === 'empty-glass') {
    return (
      <div className="sl-demo-optical-stage">
        <div className="sl-demo-optical-glass">
          <div className="sl-demo-optical-pill">Optical Liquid Glass · 0 blur()</div>
          <p className="sl-demo-optical-copy">
            Clean refraction over living flowers and drifting fireflies.
          </p>
          <div className="sl-demo-optical-input" aria-hidden="true">
            <Search size={14} />
            <span>Type a URL or search…</span>
            <span className="sl-demo-optical-btn">Open</span>
          </div>
        </div>
      </div>
    );
  }

  if (card.kind === 'web') {
    return (
      <div className="sl-demo-web-body">
        <p className="sl-demo-web-summary">{card.summary}</p>
        <ul className="sl-demo-web-list">
          {card.highlights.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      </div>
    );
  }

  if (card.kind === 'metric') {
    const pts = card.series
      .map((v, i) => {
        const x = (i / (card.series.length - 1)) * 180;
        const y = 40 - (v / 100) * 34;
        return `${x.toFixed(1)},${y.toFixed(1)}`;
      })
      .join(' ');
    return (
      <div>
        <div className="sl-demo-metric-val tnum">{card.value}</div>
        <div className="sl-demo-metric-delta tnum">{card.delta}</div>
        <svg className="sl-demo-sparkline" viewBox="0 0 180 44" aria-hidden="true">
          <polyline
            fill="none"
            stroke={accent}
            strokeWidth="2.5"
            strokeLinecap="round"
            strokeLinejoin="round"
            points={pts}
          />
        </svg>
      </div>
    );
  }

  if (card.kind === 'ring') {
    const r = 24;
    const c = 2 * Math.PI * r;
    const dash = c * (1 - card.percent / 100);
    return (
      <div className="sl-demo-ring-wrap">
        <svg width="64" height="64" viewBox="0 0 64 64" aria-hidden="true">
          <circle cx="32" cy="32" r={r} fill="none" stroke="var(--sl-cell)" strokeWidth="7" />
          <circle
            cx="32"
            cy="32"
            r={r}
            fill="none"
            stroke={accent}
            strokeWidth="7"
            strokeLinecap="round"
            strokeDasharray={c}
            strokeDashoffset={dash}
            transform="rotate(-90 32 32)"
          />
        </svg>
        <div>
          <div className="sl-demo-metric-val tnum">{card.percent}%</div>
          <div className="sl-demo-card-domain">{card.caption}</div>
        </div>
      </div>
    );
  }

  if (card.kind === 'bars') {
    return (
      <div className="sl-demo-bars" aria-hidden="true">
        {card.bars.map((val, idx) => (
          <div
            key={idx}
            className="sl-demo-bar-col"
            data-active={idx === card.activeBar ? 'true' : undefined}
            style={{ height: `${val}%`, '--sl-accent': accent }}
          />
        ))}
      </div>
    );
  }

  return (
    <ul className="sl-demo-tasks">
      {card.items.map((item, idx) => (
        <li key={item.label}>
          <button
            type="button"
            className="sl-demo-task-btn"
            aria-pressed={item.done}
            data-done={item.done ? 'true' : undefined}
            onClick={() => onToggleTask(card.id, idx)}
          >
            {item.done ? (
              <CheckCircle2 size={15} style={{ color: accent, flexShrink: 0 }} aria-hidden="true" />
            ) : (
              <Circle size={15} style={{ color: 'var(--sl-ink-soft)', flexShrink: 0 }} aria-hidden="true" />
            )}
            <span>{item.label}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}

export function InteractiveDemo({ renderedScheme }) {
  const [spaceIndex, setSpaceIndex] = useState(0);
  const [previewIndex, setPreviewIndex] = useState(null);
  const [editMode, setEditMode] = useState(false);
  const [focusedCardId, setFocusedCardId] = useState(null);
  const [spacesState, setSpacesState] = useState(DEMO_SPACES);
  const [draggingUi, setDraggingUi] = useState(false);
  const [demoPaused, setDemoPaused] = useState(false);

  const dockRef = useRef(null);
  const barPathRef = useRef(null);
  const beadRef = useRef(null);
  const glowRef = useRef(null);
  const tabRefs = useRef([]);
  const uid = useId();
  const tabId = (idx) => `${uid}-tab-${idx}`;
  const panelId = `${uid}-panel`;

  const springRef = useRef({
    x: 0,
    v: 0,
    target: 0,
    width: 440,
    dragging: false,
    rafId: 0,
    lastNow: 0,
    lastPx: 0,
    lastT: 0,
  });

  const displayIndex = previewIndex ?? spaceIndex;
  const currentSpace = spacesState[displayIndex] ?? spacesState[0];
  const activeGarden = getStarVidById(currentSpace.gardenId) ?? STAR_VIDS[0];
  const spaceAccent = activeGarden.palette.accent;

  const cycleSpaceGarden = () => {
    setSpacesState((prev) =>
      prev.map((space, idx) => {
        if (idx !== displayIndex) return space;
        const gIdx = STAR_VIDS.findIndex((g) => g.id === space.gardenId);
        const nextG = STAR_VIDS[(gIdx + 1) % STAR_VIDS.length] ?? STAR_VIDS[0];
        return { ...space, gardenId: nextG.id };
      }),
    );
  };

  const isReducedMotion = () =>
    window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;

  const measureCenters = useCallback(() => {
    const width = dockRef.current?.clientWidth || springRef.current.width || 440;
    springRef.current.width = width;
    const dom = spacesState.map((_, idx) => {
      const btn = tabRefs.current[idx];
      return btn && btn.offsetWidth > 0 ? btn.offsetLeft + btn.offsetWidth / 2 : null;
    });
    if (dom.every((c) => c !== null)) return dom;
    const inner = Math.max(1, width - 68);
    const step = inner / spacesState.length;
    return spacesState.map((_, idx) => 34 + step * (idx + 0.5));
  }, [spacesState]);

  const drawFrame = useCallback(() => {
    const s = springRef.current;
    const { sL, sR, squash } = isReducedMotion()
      ? { sL: 14, sR: 14, squash: 1 }
      : computeShoulders(s.v);
    const { d, cx } = computeBarPath(s.width, s.x, sL, sR);

    if (barPathRef.current) {
      barPathRef.current.setAttribute('d', d);
    }
    if (beadRef.current) {
      beadRef.current.style.transform = `translate(${cx - BEAD_R}px, ${DOCK_TOP - BEAD_LIFT - BEAD_R}px) scale(${squash}, ${1 / squash})`;
    }
    if (glowRef.current) {
      glowRef.current.style.transform = `translateX(${cx}px)`;
    }
  }, []);

  const stopRaf = useCallback(() => {
    if (springRef.current.rafId) {
      cancelAnimationFrame(springRef.current.rafId);
      springRef.current.rafId = 0;
    }
  }, []);

  const kickSpring = useCallback(() => {
    const s = springRef.current;
    if (s.rafId) return;
    s.lastNow = performance.now();

    const step = (now) => {
      const state = springRef.current;
      const dt = Math.min(0.032, (now - state.lastNow) / 1000 || 0.016);
      state.lastNow = now;

      if (!state.dragging) {
        const a = SPRING_STIFF * (state.target - state.x) - SPRING_DAMP * state.v;
        state.v += a * dt;
        state.x += state.v * dt;
        if (Math.abs(state.target - state.x) < 0.3 && Math.abs(state.v) < 4) {
          state.x = state.target;
          state.v = 0;
        }
      } else {
        // Pointer held still: let the drag velocity (and the shoulder squash) relax.
        state.v *= Math.exp(-12 * dt);
        if (Math.abs(state.v) < 1) state.v = 0;
      }

      drawFrame();

      if (state.dragging || state.v !== 0 || state.x !== state.target) {
        state.rafId = requestAnimationFrame(step);
      } else {
        state.rafId = 0;
      }
    };

    s.rafId = requestAnimationFrame(step);
  }, [drawFrame]);

  // Latest values for the long-lived ResizeObserver below (it must not be recreated, nor snap the
  // bead, every time the space or a card changes).
  const spaceIndexRef = useRef(spaceIndex);
  const measureCentersRef = useRef(measureCenters);
  useLayoutEffect(() => {
    spaceIndexRef.current = spaceIndex;
    measureCentersRef.current = measureCenters;
  });

  useLayoutEffect(() => {
    const sync = (initial) => {
      const centers = measureCentersRef.current();
      const s = springRef.current;
      s.target = centers[spaceIndexRef.current] ?? s.width / 2;
      if (s.dragging) return;
      // A running spring just heads for the re-measured target; only a resting bead snaps.
      if (s.rafId && !initial) return;
      s.x = s.target;
      s.v = 0;
      stopRaf();
      drawFrame();
    };
    sync(true);

    const el = dockRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return undefined;
    const ro = new ResizeObserver(() => sync(false));
    ro.observe(el);
    return () => ro.disconnect();
  }, [drawFrame, stopRaf]);

  useEffect(() => stopRaf, [stopRaf]);

  useEffect(() => {
    if (!focusedCardId) return undefined;
    const onKey = (e) => {
      if (e.key === 'Escape') {
        setFocusedCardId(null);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [focusedCardId]);

  const selectSpace = useCallback(
    (idx, focusTab) => {
      const clamped = Math.max(0, Math.min(spacesState.length - 1, idx));
      setFocusedCardId(null);
      setSpaceIndex(clamped);

      const centers = measureCenters();
      const s = springRef.current;
      s.target = centers[clamped] ?? s.width / 2;

      if (isReducedMotion()) {
        s.x = s.target;
        s.v = 0;
        stopRaf();
        drawFrame();
      } else {
        kickSpring();
      }

      if (focusTab) {
        tabRefs.current[clamped]?.focus();
      }
    },
    [spacesState.length, measureCenters, drawFrame, kickSpring, stopRaf],
  );

  const handleDockKeyDown = (event) => {
    if (event.key === 'ArrowRight') {
      event.preventDefault();
      selectSpace(spaceIndex + 1, true);
    } else if (event.key === 'ArrowLeft') {
      event.preventDefault();
      selectSpace(spaceIndex - 1, true);
    } else if (event.key === 'Home') {
      event.preventDefault();
      selectSpace(0, true);
    } else if (event.key === 'End') {
      event.preventDefault();
      selectSpace(spacesState.length - 1, true);
    }
  };

  const handleBeadPointerDown = (event) => {
    if (typeof event.button === 'number' && event.button !== 0) return;
    const s = springRef.current;
    s.dragging = true;
    s.v = 0;
    s.lastPx = event.clientX;
    s.lastT = performance.now();
    setDraggingUi(true);
    setPreviewIndex(spaceIndex);
    try {
      event.currentTarget.setPointerCapture(event.pointerId);
    } catch {
      // Ignore capture errors in synthetic events
    }
    if (!isReducedMotion()) kickSpring();
  };

  const handleBeadPointerMove = (event) => {
    const s = springRef.current;
    if (!s.dragging) return;
    const rect = dockRef.current?.getBoundingClientRect();
    const width = rect && rect.width > 0 ? rect.width : s.width;
    const left = rect ? rect.left : 0;
    const nx = clampBeadX(event.clientX - left, width);
    const now = performance.now();

    if (isReducedMotion()) {
      s.v = 0;
    } else {
      const dtMs = Math.max(1, now - s.lastT);
      const instV = ((event.clientX - s.lastPx) / dtMs) * 1000;
      s.v = s.v * 0.6 + instV * 0.4;
    }

    s.width = width;
    s.x = nx;
    s.lastPx = event.clientX;
    s.lastT = now;

    const centers = measureCenters();
    setPreviewIndex(findNearestIndex(nx, centers));
    drawFrame();
  };

  const handleBeadRelease = () => {
    const s = springRef.current;
    if (!s.dragging) return;
    s.dragging = false;
    setDraggingUi(false);
    const centers = measureCenters();
    const nearest = findNearestIndex(s.x, centers);
    setPreviewIndex(null);
    selectSpace(nearest, false);
  };

  const toggleCardSize = (cardId) => {
    setSpacesState((prev) =>
      prev.map((space, idx) =>
        idx !== displayIndex
          ? space
          : {
              ...space,
              cards: space.cards.map((card) =>
                card.id !== cardId
                  ? card
                  : { ...card, cols: card.cols === 6 ? 3 : card.cols === 3 ? 12 : 6 },
              ),
            },
      ),
    );
  };

  const swapCardOrder = (cardIdx) => {
    setSpacesState((prev) =>
      prev.map((space, idx) => {
        if (idx !== displayIndex || space.cards.length < 2) return space;
        const nextIdx = (cardIdx + 1) % space.cards.length;
        const copy = [...space.cards];
        const tmp = copy[cardIdx];
        copy[cardIdx] = copy[nextIdx];
        copy[nextIdx] = tmp;
        return { ...space, cards: copy };
      }),
    );
  };

  const toggleTask = (cardId, itemIdx) => {
    setSpacesState((prev) =>
      prev.map((space, idx) =>
        idx !== displayIndex
          ? space
          : {
              ...space,
              cards: space.cards.map((card) =>
                card.id !== cardId
                  ? card
                  : {
                      ...card,
                      items: card.items.map((it, j) =>
                        j === itemIdx ? { ...it, done: !it.done } : it,
                      ),
                    },
              ),
            },
      ),
    );
  };

  const focusedCard = currentSpace.cards.find((c) => c.id === focusedCardId) ?? null;

  return (
    <section id="demo" className="section">
      <div className="wrap">
        <h1 className="h2">Try it right here.</h1>
        <p className="lead">
          Click “Edit” to reveal grid cells, resize or reorder cards, open any card in Focus Mode,
          or drag the droplet below to glide between spaces.
        </p>

        <div className="sl-demo-shell" style={{ '--sl-accent': spaceAccent }}>
          <div className="sl-demo-bar">
            <div className="sl-demo-bar-left">
              <BrandMark size={18} />
              <strong>Starlight</strong>
              <span className="sl-demo-space-chip">
                {currentSpace.privateSpace ? (
                  <Lock size={12} aria-hidden="true" />
                ) : (
                  <span
                    className="sl-demo-space-dot"
                    style={{ backgroundColor: spaceAccent }}
                    aria-hidden="true"
                  />
                )}
                <span>{currentSpace.name}</span>
              </span>
            </div>

            <div className="sl-demo-bar-center" aria-hidden="true">
              <span>Search or open card…</span>
              <span>Ctrl+K</span>
            </div>

            <div className="sl-demo-bar-right">
              <button
                type="button"
                className="sl-demo-tool-btn"
                onClick={cycleSpaceGarden}
                title="Switch floral background & color for this space"
              >
                <Sparkles size={14} aria-hidden="true" />
                <span>{activeGarden.name}</span>
              </button>
              <button
                type="button"
                className="sl-demo-icon-btn"
                aria-label={demoPaused ? 'Resume demo garden' : 'Pause demo garden'}
                onClick={() => setDemoPaused((p) => !p)}
              >
                {demoPaused ? <Play size={14} aria-hidden="true" /> : <Pause size={14} aria-hidden="true" />}
              </button>
              <button
                type="button"
                className="sl-demo-tool-btn"
                data-active={editMode ? 'true' : undefined}
                aria-pressed={editMode}
                onClick={() => setEditMode((v) => !v)}
              >
                <Pencil size={14} aria-hidden="true" />
                <span>{editMode ? 'Editing' : 'Edit'}</span>
              </button>
            </div>
          </div>

          <div
            id={panelId}
            className="sl-demo-canvas"
            role="tabpanel"
            aria-labelledby={tabId(displayIndex)}
            data-edit={editMode ? 'true' : 'false'}
          >
            <GardenBackground
              gardenId={activeGarden.id}
              paused={demoPaused}
              className="sl-demo-garden-canvas"
              interactive={false}
            />
            <div className="sl-demo-constellation" aria-hidden="true">
              {Array.from({ length: 60 }, (_, idx) => {
                const col = idx % 12;
                const row = Math.floor(idx / 12);
                const delay = (col + row) * 18;
                return (
                  <div
                    key={idx}
                    className="sl-demo-grid-cell"
                    style={{ '--cell-delay': `${delay}ms` }}
                  />
                );
              })}
            </div>

            {focusedCard ? (
              <div className="sl-demo-focus" role="region" aria-label={`Focus Mode: ${focusedCard.title}`}>
                <div className="sl-demo-card-head">
                  <div className="sl-demo-card-title-wrap">
                    <span className="sl-demo-card-title">{focusedCard.title}</span>
                    {focusedCard.domain ? (
                      <span className="sl-demo-card-domain">· {focusedCard.domain}</span>
                    ) : null}
                    <span className="sl-demo-mini-pill">Focus Mode</span>
                  </div>
                  <button
                    type="button"
                    className="sl-demo-tool-btn"
                    onClick={() => setFocusedCardId(null)}
                  >
                    <Minimize2 size={14} aria-hidden="true" />
                    <span>Exit (Esc)</span>
                  </button>
                </div>

                <DemoCardBody
                  card={focusedCard}
                  accent={spaceAccent}
                  onToggleTask={toggleTask}
                />

                <div className="sl-demo-card-foot">
                  <span>In Starlight, corners snap to 0 px when entering Focus Mode.</span>
                  <span>Press Esc to return to the grid</span>
                </div>
              </div>
            ) : (
              <div className="sl-demo-cards">
                {currentSpace.cards.map((card, cardIdx) => (
                  <article
                    key={card.id}
                    className="sl-demo-card"
                    data-kind={card.kind}
                    style={{ '--cols': card.cols }}
                    aria-label={`Card: ${card.title}`}
                  >
                    <div>
                      <div className="sl-demo-card-head">
                        <div className="sl-demo-card-title-wrap">
                          <span className="sl-demo-grip" aria-hidden="true">
                            ⠿
                          </span>
                          <span className="sl-demo-card-title">{card.title}</span>
                          {card.domain ? (
                            <span className="sl-demo-card-domain">{card.domain}</span>
                          ) : null}
                        </div>

                        <div className="sl-demo-card-actions">
                          <span className="sl-demo-mini-pill">{card.pill}</span>
                          <button
                            type="button"
                            className="sl-demo-icon-btn"
                            aria-label={`Expand ${card.title}`}
                            title="Focus Mode"
                            onClick={() => setFocusedCardId(card.id)}
                          >
                            <Maximize2 size={14} aria-hidden="true" />
                          </button>
                        </div>
                      </div>

                      <DemoCardBody
                        card={card}
                        accent={spaceAccent}
                        onToggleTask={toggleTask}
                      />
                    </div>

                    <div className="sl-demo-card-foot">
                      <span className="tnum">{card.cols}×{card.rows} cells</span>
                      {editMode ? (
                        <div className="sl-demo-edit-controls">
                          <button
                            type="button"
                            className="sl-demo-chip-btn"
                            onClick={() => toggleCardSize(card.id)}
                          >
                            Size ({card.cols} col)
                          </button>
                          <button
                            type="button"
                            className="sl-demo-chip-btn"
                            onClick={() => swapCardOrder(cardIdx)}
                          >
                            <ArrowLeftRight size={11} style={{ marginRight: 4 }} aria-hidden="true" />
                            Move
                          </button>
                        </div>
                      ) : (
                        <span>{currentSpace.subtitle}</span>
                      )}
                    </div>
                  </article>
                ))}
              </div>
            )}
          </div>

          <div className="sl-demo-dock-area">
            {editMode ? (
              <div className="sl-demo-edit-banner" role="region" aria-label="Edit mode active">
                <span>Edit mode · Adjust cards or switch spaces</span>
                <button
                  type="button"
                  className="sl-demo-edit-done"
                  onClick={() => setEditMode(false)}
                >
                  <Check size={13} style={{ marginRight: 4 }} aria-hidden="true" />
                  Done
                </button>
              </div>
            ) : null}

            <div
              ref={dockRef}
              className="sl-demo-dock"
              style={{ '--dock-acc': spaceAccent }}
            >
              <div ref={glowRef} className="sl-demo-dock-glow" aria-hidden="true" />

              <svg aria-hidden="true">
                <path ref={barPathRef} className="sl-demo-dock-bar" />
              </svg>

              <div
                className="sl-demo-dock-tabs"
                role="tablist"
                aria-label="Starlight spaces"
                onKeyDown={handleDockKeyDown}
              >
                {spacesState.map((space, idx) => {
                  const selected = idx === displayIndex;
                  const tabAcc = renderedScheme === 'dark' ? space.accentDark : space.accent;
                  return (
                    <button
                      key={space.id}
                      ref={(el) => {
                        tabRefs.current[idx] = el;
                      }}
                      type="button"
                      role="tab"
                      id={tabId(idx)}
                      aria-controls={panelId}
                      className="sl-demo-dock-tab"
                      aria-selected={selected}
                      tabIndex={selected ? 0 : -1}
                      aria-label={space.name}
                      style={{ '--tab-acc': tabAcc }}
                      onClick={() => selectSpace(idx, false)}
                    >
                      <DockSvgIcon icon={space.icon} />
                      <span className="sl-demo-dock-label">{space.name}</span>
                    </button>
                  );
                })}
              </div>

              <button
                ref={beadRef}
                type="button"
                className="sl-demo-bead"
                data-dragging={draggingUi ? 'true' : undefined}
                tabIndex={-1}
                aria-hidden="true"
                onPointerDown={handleBeadPointerDown}
                onPointerMove={handleBeadPointerMove}
                onPointerUp={handleBeadRelease}
                onPointerCancel={handleBeadRelease}
                onLostPointerCapture={handleBeadRelease}
              >
                <DockSvgIcon icon={currentSpace.icon} />
              </button>
            </div>

            <p className="sl-demo-hint">
              Click a space, <strong>drag the droplet</strong> across the bar, or use{' '}
              <code>←</code> and <code>→</code>.
            </p>
          </div>
        </div>
      </div>
    </section>
  );
}
