/* ══════════════════════════════════════════════
   Sprite — expressive site guide widget
   Single-file drop-in. No dependencies.

   Sprite is a small rounded triangle with arms, legs and a face: the
   first friendly face a visitor meets. He answers questions, explains,
   points the way and changes colour and pose with his mood.

   Source of truth: github.com/luishowin/sprite
   Website copy:    docs/assets/JS/sprite.js

   The file contains three layers:
     1. SpriteEmotion  — body rig, poses, animation and idle state
     2. SpriteChat     — injected widget, chat and offline fallback
     3. Configuration  — the only place site-specific values live

   The Cloudflare Worker lives in worker/sprite-proxy.js in the
   standalone repo, and cloudflare-worker/sprite-proxy.js on the site.
   The API key never exists in this file.
   ═══════════════════════════════════════════════ */

const SPRITE_CONFIG = Object.assign({
  /* The deployed proxy that holds the Fireworks key. Set to '' to run
     fully offline. The standalone demo overrides this before load. */
  apiUrl: 'https://sprite-proxy.howin329.workers.dev',
  maxHistory: 12,

  /* Optional idle overrides, merged into the controller timings. */
  idle: {},

  /* Presentation durations for conversational reactions. */
  ui: {
    reply: 2600,
    excited: 2400,
    sad: 4800,
    default: 2200,
    typing: 12000,
    open: 2000,
    greeting: 2500,
    navigate: 2200,
    intro: 4000,
  },

  /* Site navigation used by the offline responses. */
  sections: {
    services: '/services/', labs: '/labs/', shop: '/shop/',
    work: '/work/', contact: '/contact/',
  },

  /* The built-in offline engine answers as Beben Design. A different site
     sets this to false so the widget never speaks another site's copy.
     Unreachable-brain replies then use offlineText below. */
  offline: true,
  offlineText: '',

  /* First message shown in an empty conversation. Empty keeps the default. */
  greeting: '',

  /* Sprite introduces himself the first time a visitor opens the chat:
     a few short beats, each with its own pose. Null keeps the built-in
     script, an array of { text, emotion } replaces it, and false turns the
     introduction off so the greeting above is shown instead. */
  intro: null,

  /* Body colour. palette overrides any mood colour by name (green, blue,
     coral, yellow, pink). color locks Sprite to one colour for every mood. */
  palette: null,
  color: '',

  /* Quick chips offered in an empty conversation. Null keeps the built-in
     page-aware Beben set. A plain array replaces it on every page. */
  chips: null,

  /* Rotating launcher lines. Null keeps the built-in set; the first entry is
     also the initial label. */
  pillTexts: null,

  /* Extra external origins the chat may link to, e.g.
     ['https://github.com/luishowin', 'https://luishowin.github.io'].
     Match is by prefix and must end at a path, query or fragment boundary. */
  linkHosts: [],
}, window.SPRITE_CONFIG || {});

/* ─────────────────────────────────────────────
   SpriteEmotion
   ───────────────────────────────────────────── */

const SpriteEmotion = (() => {
  'use strict';

  const TIMINGS = Object.assign({
    blinkFirstMin: 1200,
    blinkFirstMax: 2600,
    blinkMin: 4000,
    blinkMax: 7000,
    doubleBlinkChance: 0.22,
    doubleBlinkGapMin: 140,
    doubleBlinkGapMax: 260,
    blinkDuration: 140,

    lookAroundAfterMin: 5000,
    lookAroundAfterMax: 10000,
    idleLookMin: 7000,
    idleLookMax: 14000,
    sleepAfter: 60000,
    wakeSmile: 1400,
    lookDurationMin: 2200,
    lookDurationMax: 3600,
    lookMoveMin: 420,
    lookMoveMax: 780,
  }, SPRITE_CONFIG.idle || {});

  const LEGACY = {
    idle: 'neutral', dancing: 'excited', guessing: 'confused',
    bored: 'unsure', angry: 'determined', talking: 'speaking', smiling: 'happy-closed',
    'smug-proud': 'content', sad: 'concerned', suspicious: 'focused',
    unimpressed: 'unsure', sleeping: 'sleep',
  };

  /* Mood colours. The body takes one per expression; a site can override any
     of them with SPRITE_CONFIG.palette, or lock one colour with .color. */
  const PALETTE = Object.assign({
    green: '#8BCB9B',
    blue: '#8ED1E1',
    coral: '#F5836B',
    yellow: '#FFD45E',
    pink: '#F6B4B6',
  }, SPRITE_CONFIG.palette || {});
  const INK = '#1F3347';
  const CREAM = '#EFE3CF';
  const CORAL = '#F5836B';

  function moodColor(mood) {
    if (SPRITE_CONFIG.color) return SPRITE_CONFIG.color;
    return PALETTE[mood] || PALETTE.green;
  }

  /* Sheet order also defines the public picker order.
     mood   body colour        pose   arm and leg rig (POSES)
     eyes   EYES shape         mouth  MOUTHS shape
     prop   held object        accent floating mark above the head */
  const EMOTIONS = {
    neutral: { mood: 'green', pose: 'rest', mouth: 'smile', priority: 1, persistent: true },
    curious: { mood: 'yellow', pose: 'chin', mouth: 'o', accent: 'question', tilt: -4, duration: 3000 },
    thinking: { mood: 'yellow', pose: 'chin', mouth: 'flat', accent: 'ellipsis' },
    understanding: { mood: 'green', pose: 'hips', eyes: 'smile', mouth: 'smile' },
    happy: { mood: 'green', pose: 'open', eyes: 'smile', mouth: 'grin', accent: 'lines', priority: 18, reaction: 'happy' },
    excited: { mood: 'green', pose: 'cheer', eyes: 'smile', mouth: 'grin', accent: 'lines', priority: 24, reaction: 'excited', duration: 1800 },
    surprised: { mood: 'yellow', pose: 'shrug', eyes: 'wide', mouth: 'o', accent: 'exclamation' },
    realized: { mood: 'green', pose: 'idea', mouth: 'grin', prop: 'bulb' },
    acknowledging: { mood: 'green', pose: 'hips', eyes: 'smile', mouth: 'smile', tilt: 3 },
    working: { mood: 'blue', pose: 'book', eyes: 'focus', mouth: 'flat', prop: 'clipboard' },
    processing: { mood: 'blue', pose: 'chin', eyes: 'dash', mouth: 'flat', accent: 'ellipsis' },
    typing: { mood: 'blue', pose: 'phone', mouth: 'smile', prop: 'phone' },
    searching: { mood: 'coral', pose: 'peer', eyes: 'wide', right: 'focus', mouth: 'o', prop: 'magnifier' },
    reading: { mood: 'blue', pose: 'book', mouth: 'smile', prop: 'map' },
    tools: { mood: 'blue', pose: 'hold', eyes: 'focus', mouth: 'flat', prop: 'wrench' },
    'writing-creating': { mood: 'yellow', pose: 'book', eyes: 'focus', mouth: 'smirk', prop: 'clipboard' },
    listening: { mood: 'blue', pose: 'ear', mouth: 'flat', accent: 'sound', ax: 6 },
    speaking: { mood: 'blue', pose: 'present', mouth: 'grin', prop: 'bubble' },
    'happy-closed': { mood: 'green', pose: 'rest', eyes: 'closed-smile', mouth: 'smile', priority: 10 },
    content: { mood: 'green', pose: 'hips', eyes: 'smile', mouth: 'smirk', accent: 'note', reaction: 'proud', priority: 20, duration: 3200 },
    focused: { mood: 'coral', pose: 'chin', eyes: 'focus', mouth: 'flat', priority: 16, duration: 4000 },
    determined: { mood: 'coral', pose: 'guard', eyes: 'determined', mouth: 'flat' },
    concerned: { mood: 'pink', pose: 'clasp', eyes: 'concern', mouth: 'frown', priority: 20, duration: 5000 },
    confused: { mood: 'pink', pose: 'scratch', right: 'dash', mouth: 'o', accent: 'question', ax: 30, tilt: 5, duration: 3500 },
    unsure: { mood: 'pink', pose: 'shrug', eyes: 'unsure', mouth: 'wavy', priority: 12, duration: 3000 },
    tired: { mood: 'blue', pose: 'sit', eyes: 'tired', mouth: 'flat' },
    sleep: { mood: 'blue', pose: 'sit', eyes: 'sleep', mouth: 'o', accent: 'zz', persistent: true, priority: 0 },
    error: { mood: 'coral', pose: 'shrug', eyes: 'cross', mouth: 'wavy', accent: 'alarm' },
    warn: { mood: 'yellow', pose: 'stop', eyes: 'wide', mouth: 'flat', accent: 'warn' },
    success: { mood: 'green', pose: 'thumb', eyes: 'smile', mouth: 'grin', prop: 'thumb', accent: 'lines', ax: 2 },
    'love-like': { mood: 'pink', pose: 'clasp', eyes: 'heart', mouth: 'grin', accent: 'heart' },
    'idle-blink': { mood: 'green', pose: 'rest', right: 'closed-smile', mouth: 'smile' },
    /* The customer-care set: greeting, directions and explanations. */
    waving: { mood: 'green', pose: 'wave', eyes: 'smile', mouth: 'grin', accent: 'lines', ax: 96, ay: 0, priority: 18, duration: 2600, reaction: 'happy' },
    welcoming: { mood: 'coral', pose: 'open', eyes: 'smile', mouth: 'grin', priority: 18, duration: 3000, reaction: 'happy' },
    pointing: { mood: 'coral', pose: 'point', mouth: 'grin', accent: 'lines', ax: -10, ay: 26, priority: 18, duration: 2600 },
    directions: { mood: 'yellow', pose: 'sign', mouth: 'smile', prop: 'signpost', duration: 3000 },
    presenting: { mood: 'blue', pose: 'present', mouth: 'grin', prop: 'card', duration: 3000 },
    location: { mood: 'blue', pose: 'hug', mouth: 'smile', prop: 'pin', duration: 3000 },
  };
  const LOOK = { priority: 2, duration: 3000, mood: 'green', pose: 'rest', mouth: 'smile' };

  /* Arm rig. Each arm is [upper, fore, hand]: the upper arm's angle from
     hanging straight down, then the forearm's bend relative to it, both in
     degrees, positive away from the body. The right arm is mirrored, so one
     set of numbers describes either side. prop names the hand that holds the
     emotion's prop. y lowers the whole upper body, for sitting. */
  const POSES = {
    rest: { l: [28, -8, 'open'], r: [28, -8, 'open'] },
    wave: { l: [28, -8, 'open'], r: [135, 35, 'open'] },
    point: { l: [112, -6, 'point'], r: [50, -110, 'fist'], legs: 'step' },
    hips: { l: [50, -110, 'fist'], r: [50, -110, 'fist'], legs: 'wide' },
    chin: { l: [50, -110, 'fist'], r: [-75, -23, 'fist'] },
    scratch: { l: [50, -110, 'fist'], r: [170, 57, 'open'] },
    shrug: { l: [60, 60, 'open'], r: [60, 60, 'open'], legs: 'wide' },
    cheer: { l: [150, 20, 'fist'], r: [150, 20, 'fist'], legs: 'wide' },
    open: { l: [95, 12, 'open'], r: [95, 12, 'open'], legs: 'wide' },
    thumb: { l: [50, -110, 'fist'], r: [40, 110, 'none'], prop: 'r' },
    idea: { l: [50, -110, 'fist'], r: [150, 15, 'point'], prop: 'r' },
    hold: { l: [28, -8, 'open'], r: [40, 60, 'grip'], prop: 'r' },
    peer: { l: [-50, -79, 'grip'], r: [50, -110, 'fist'], prop: 'l' },
    sign: { l: [36, 50, 'grip'], r: [50, -110, 'fist'], prop: 'l' },
    hug: { l: [28, -8, 'open'], r: [24, 20, 'grip'], prop: 'r' },
    book: { l: [-10, -80, 'grip'], r: [-10, -80, 'grip'], prop: 'l' },
    phone: { l: [-6, -70, 'grip'], r: [-6, -70, 'grip'], prop: 'l' },
    clasp: { l: [-10, -80, 'fist'], r: [-10, -80, 'fist'] },
    ear: { l: [50, -110, 'fist'], r: [140, 117, 'open'] },
    present: { l: [28, -8, 'open'], r: [45, 40, 'open'], prop: 'r' },
    guard: { l: [40, 120, 'fist'], r: [40, 120, 'fist'], legs: 'wide' },
    stop: { l: [50, -110, 'fist'], r: [100, 60, 'open'], prop: '' },
    sit: { l: [4, -46, 'open'], r: [4, -46, 'open'], legs: 'sit', y: 28 },
  };

  /* Face. Eyes sit in 0-centred local space so blinking and the --eye-*
     geometry vars work exactly as before. */
  const HEART = 'M0 8C-16 -1 -7 -13 0 -6C8 -14 16 -2 0 8Z';
  const line = (d, width) => `<path d="${d}" fill="none" stroke="currentColor" stroke-width="${width || 2}" stroke-linecap="round" stroke-linejoin="round"/>`;
  const EYES = {
    open: '<ellipse rx="2.6" ry="3.6"/>',
    wide: '<ellipse rx="3.3" ry="4.3"/><circle cx="1" cy="-1.6" r="1.1" fill="white"/>',
    smile: line('M-3.6 1.4Q0 -3.6 3.6 1.4', 2.1),
    'closed-smile': line('M-3.8 1.6Q0 -3.4 3.8 1.6', 2.1),
    dash: '<rect x="-3.4" y="-1.1" width="6.8" height="2.2" rx="1.1"/>',
    focus: '<ellipse cy="0.8" rx="2.3" ry="2.9"/>' + line('M-4 -5.2L3.4 -3.4', 1.8),
    determined: '<path d="M-2.6 -1.2H2.6V0.6Q2.6 3.6 0 3.6Q-2.6 3.6 -2.6 0.6Z"/>' + line('M-4.2 -5.4L3.6 -2.4', 1.9),
    concern: '<ellipse cy="0.6" rx="2.4" ry="3.2"/>' + line('M-3.8 -4L3 -6.4', 1.8),
    unsure: '<path d="M-2.7 -0.6H2.7V0.8Q2.7 3.8 0 3.8Q-2.7 3.8 -2.7 0.8Z"/>' + line('M-3.6 -3.6H3.4', 1.7),
    tired: '<path d="M-3.2 0.2Q0 1.2 3.2 0.2Q3 3.6 0 3.7Q-3 3.6 -3.2 0.2Z"/>' + line('M-3.4 0.2Q0 1.2 3.4 0.2', 1.6),
    sleep: line('M-3.6 -0.6Q0 3 3.6 -0.6', 2),
    cross: line('M-2.8 -2.8L2.8 2.8M-2.8 2.8L2.8 -2.8', 1.9),
    heart: `<path d="${HEART}" transform="scale(0.36)" fill="${CORAL}"/>`,
  };
  /* Brows read as a pair, so these shapes are mirrored for the right eye. */
  const MIRRORED_EYES = new Set(['focus', 'determined', 'concern', 'unsure']);

  const MOUTHS = {
    smile: line('M-3.8 -0.8Q0 3 3.8 -0.8', 1.9),
    grin: '<path d="M-4.8 -1.8H4.8Q4.8 4.8 0 4.8Q-4.8 4.8 -4.8 -1.8Z"/><path d="M-2.6 3.4Q0 1.4 2.6 3.4Q1.6 4.8 0 4.8Q-1.6 4.8 -2.6 3.4Z" fill="#E8606A"/>',
    o: '<ellipse cy="0.6" rx="1.9" ry="2.5"/>',
    flat: line('M-2.8 0.4H2.8', 1.9),
    frown: line('M-3.6 1.8Q0 -1.6 3.6 1.8', 1.9),
    wavy: line('M-4.2 0.6Q-2.1 -1.6 0 0.6T4.2 0.6', 1.8),
    smirk: line('M-3.4 0.6Q1 2.6 3.8 -1.4', 1.9),
  };

  /* Hands follow the forearm: local +y points along the arm. */
  const HANDS = {
    open: '<ellipse cy="3" rx="5" ry="5.6"/><circle cx="-4.4" cy="0.6" r="2.3"/>',
    fist: '<circle cy="2" r="4.9"/>',
    grip: '<circle cy="1.6" r="4.7"/>',
    point: '<circle cy="1.4" r="4.5"/><path d="M0 4V12.5" stroke="var(--sprite-arm)" stroke-width="3.6" stroke-linecap="round"/>',
    none: '',
  };

  /* Props stay upright whatever the arm does. They are drawn for the left
     hand, extending away from the body (negative x); the mirrored right arm
     flips them so they always point outward. Origin is the gripping hand. */
  const PROPS = {
    signpost: `<path d="M0 -40V22" stroke="currentColor" stroke-width="2.6" stroke-linecap="round"/>` +
      `<path d="M-2 -40H-24L-29 -35L-24 -30H-2Z" fill="${CREAM}" stroke="#CDBB9A" stroke-width="1"/>` +
      `<path d="M-2 -26H-21L-26 -21L-21 -16H-2Z" fill="${CREAM}" stroke="#CDBB9A" stroke-width="1"/>`,
    map: `<g transform="translate(15 -9)"><path d="M-19 -11L0 -8L19 -11V9L0 12L-19 9Z" fill="${CREAM}" stroke="#CDBB9A" stroke-width="1"/>` +
      `<path d="M0 -8V12" stroke="#D8C9AE" stroke-width="1.2"/>` +
      `<path d="M9 4C5.5 0 5 -1.5 5 -3A4 4 0 0 1 13 -3C13 -1.5 12.5 0 9 4Z" fill="${CORAL}"/><circle cx="9" cy="-3" r="1.4" fill="white"/></g>`,
    magnifier: `<path d="M0 0L-3 -9" stroke="currentColor" stroke-width="3.4" stroke-linecap="round"/>` +
      `<circle cx="-6" cy="-17" r="8.5" fill="rgba(255,255,255,0.55)" stroke="currentColor" stroke-width="2.4"/>`,
    pin: `<g transform="translate(-9 -4)"><path d="M0 16C-11 3 -13 -3 -13 -8A13 13 0 0 1 13 -8C13 -3 11 3 0 16Z" fill="${CORAL}"/>` +
      '<circle cy="-8" r="5" fill="white"/></g>',
    card: `<g transform="translate(-14 -32)"><rect x="-16" y="-11" width="34" height="21" rx="3.5" fill="${CREAM}" stroke="#CDBB9A" stroke-width="1"/>` +
      `<path d="M-9 4C-12 0.5 -12.6 -1 -12.6 -2.4A3.6 3.6 0 0 1 -5.4 -2.4C-5.4 -1 -6 0.5 -9 4Z" fill="${CORAL}"/>` +
      `<path d="M-1 -4H12M-1 0H12M-1 4H8" stroke="${INK}" stroke-width="1.6" stroke-linecap="round"/></g>`,
    bubble: `<g transform="translate(-12 -30)"><path d="M-14 -9Q-14 -14 -9 -14H11Q16 -14 16 -9V2Q16 7 11 7H0L-6 12L-5 7H-9Q-14 7 -14 2Z" fill="${CREAM}" stroke="#CDBB9A" stroke-width="1"/>` +
      `<path d="M-7 -6H9M-7 -1H4" stroke="${INK}" stroke-width="1.6" stroke-linecap="round"/></g>`,
    clipboard: `<g transform="translate(14 -10)"><rect x="-10" y="-13" width="20" height="25" rx="2.5" fill="${CREAM}" stroke="#CDBB9A" stroke-width="1"/>` +
      `<rect x="-5" y="-15" width="10" height="4" rx="1.5" fill="${INK}"/>` +
      `<path d="M-6 -5H6M-6 0H6M-6 5H2" stroke="${INK}" stroke-width="1.5" stroke-linecap="round"/></g>`,
    phone: `<g transform="translate(14 -6)"><rect x="-6.5" y="-10" width="13" height="19" rx="2.6" fill="${INK}"/>` +
      '<rect x="-4.5" y="-7.5" width="9" height="12" rx="1" fill="#3C5A73"/></g>',
    bulb: `<g transform="translate(0 -26)"><circle r="6.5" fill="#FFD45E" stroke="${INK}" stroke-width="1.6"/>` +
      `<path d="M-2.6 7.4H2.6M-1.8 10H1.8" stroke="${INK}" stroke-width="1.6" stroke-linecap="round"/>` +
      `<path d="M-11 -3L-14 -4.5M0 -10V-14M11 -3L14 -4.5M-8 -9L-10.5 -11.5M8 -9L10.5 -11.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></g>`,
    wrench: `<path d="M0 2L-6 -18" stroke="currentColor" stroke-width="3.4" stroke-linecap="round"/>` +
      `<path d="M-9 -27A6 6 0 1 0 -2 -18L-4 -21L-7 -20L-8.5 -23Z" fill="currentColor"/>`,
    thumb: '<circle cy="2" r="5.2" fill="var(--sprite-arm)"/>' +
      '<path d="M-1.6 -2.4V-9.4Q-1.6 -12 0.8 -12Q3.2 -12 3.2 -9.4V-2.4Z" fill="var(--sprite-arm)"/>' +
      `<path d="M-3.4 1.2H2.4M-3.4 4.2H2" stroke="${INK}" stroke-width="1.1" stroke-linecap="round" opacity=".55"/>`,
  };

  /* Floating marks above the head, in 24-unit local space. They draw in
     currentColor, which the stylesheet sets from --sprite-line so they stay
     visible on a dark widget as well as a light page. */
  function lettering(text, color, size) {
    return `<text x="12" y="20" text-anchor="middle" fill="${color || 'currentColor'}" font-family="system-ui,sans-serif" font-weight="800" font-size="${size || 22}">${text}</text>`;
  }
  const strokes = (d, color, width) => `<path d="${d}" fill="none" stroke="${color || 'currentColor'}" stroke-width="${width || 2.4}" stroke-linecap="round" stroke-linejoin="round"/>`;
  const ACCENTS = {
    question: lettering('?'),
    exclamation: lettering('!'),
    lines: strokes('M2 13L6.5 15.5M12 3V9M22 13L17.5 15.5'),
    alarm: strokes('M2 13L6.5 15.5M12 3V9M22 13L17.5 15.5', '#D9473A'),
    ellipsis: `<g fill="currentColor"><circle cx="4" cy="14" r="2.2"/><circle cx="12" cy="14" r="2.2"/><circle cx="20" cy="14" r="2.2"/></g>`,
    note: lettering('♪'),
    zz: lettering('z', '', 13).replace('x="12" y="20"', 'x="6" y="20"') + lettering('Z', '', 19).replace('x="12" y="20"', 'x="18" y="12"'),
    heart: `<g transform="translate(12 13) scale(0.85)"><path d="${HEART}" fill="${CORAL}"/></g>`,
    sound: strokes('M18 6Q22 12 18 18M13 9Q15 12 13 15'),
    warn: `<path d="M10 2Q12 -1 14 2L25 21Q26 24 23 24H1Q-2 24 0 21Z" fill="#FFD45E" stroke="${INK}" stroke-width="1.6"/>` + lettering('!', INK, 16).replace('y="20"', 'y="21"'),
  };
  function accentArt(spec) {
    const key = spec.accent;
    if (!key || !ACCENTS[key]) return '';
    const x = spec.ax == null ? 82 : spec.ax;
    const y = spec.ay == null ? -6 : spec.ay;
    return `<g transform="translate(${x} ${y}) scale(${spec.size || 1})">${ACCENTS[key]}</g>`;
  }

  const LEGS = {
    stand: '<path d="M37 96L33.6 128Q33 133.6 28 134.6Q23.6 135.6 24.8 139H47Q51 139 50.6 133.8L53 96Z"/>' +
      '<path d="M83 96L86.4 128Q87 133.6 92 134.6Q96.4 135.6 95.2 139H73Q69 139 69.4 133.8L67 96Z"/>',
    wide: '<path d="M38 96L30 128Q28.6 133.6 23.6 134.6Q19 135.8 20.4 139H42.6Q46.8 139 46.8 133.6L53 96Z"/>' +
      '<path d="M82 96L90 128Q91.4 133.6 96.4 134.6Q101 135.8 99.6 139H77.4Q73.2 139 73.2 133.6L67 96Z"/>',
    step: '<path d="M38 96L28 126Q26.4 131.6 21.4 132.8Q17 134 18.4 137.4H40.6Q44.8 137.4 45 132L53 96Z"/>' +
      '<path d="M83 96L86.4 128Q87 133.6 92 134.6Q96.4 135.6 95.2 139H73Q69 139 69.4 133.8L67 96Z"/>',
    sit: '<path d="M50 124H104Q112 124 112 131.5Q112 139 104 139H50Z"/>' +
      `<path d="M56 131.5H101" stroke="${INK}" stroke-width="1.4" stroke-linecap="round" opacity=".35"/>`,
  };

  /* One rounded triangle: head and torso together, with soft hips. */
  const BODY = 'M60 8C69 8 74 17 79 28C87 46 98 68 102 84C105 98 98 106 85 106H35C22 106 15 98 18 84C22 68 33 46 41 28C46 17 51 8 60 8Z';

  function armHTML(side) {
    return `<g class="sprite-arm sprite-arm--${side}"><path class="sprite-limb" d="M0 0V18"/>` +
      '<g transform="translate(0 18)"><g class="sprite-forearm"><g class="sprite-swing">' +
      '<path class="sprite-limb" d="M0 0V17"/>' +
      '<g transform="translate(0 17)"><g class="sprite-prop"></g><g class="sprite-hand"></g></g>' +
      '</g></g></g></g>';
  }

  function faceHTML(crop) {
    const viewBox = crop === 'bust' ? '16 8 88 88' : '0 0 120 144';
    return `<div class="sprite-motion"><div class="sprite-bounce"><svg class="sprite-face" viewBox="${viewBox}" focusable="false" aria-hidden="true">
      <g class="sprite-legs"></g>
      <g class="sprite-upper">
        <path class="sprite-body" d="${BODY}"/>
        <g transform="translate(50 50) scale(1.32)"><g class="sprite-eye sprite-eye--left"></g></g>
        <g transform="translate(70 50) scale(1.32)"><g class="sprite-eye sprite-eye--right"></g></g>
        <g transform="translate(60 63) scale(1.32)"><g class="sprite-mouth"></g></g>
        <g transform="translate(29 66)">${armHTML('l')}</g>
        <g transform="translate(91 66) scale(-1 1)">${armHTML('r')}</g>
        <g class="sprite-accent"></g>
      </g>
    </svg></div></div>`;
  }

  const mounted = [];
  const listeners = new Set();
  const holds = new Set();

  let active = { name: 'neutral', priority: 1, persistent: true };
  let base = { name: 'neutral', priority: 1 };
  let activeTimer = null;
  let transitionToken = 0;
  let blinkTimer = null;
  let blinkOffTimer = null;
  let idleTimer = null;
  let lookTimers = [];
  let reactionTimer = null;
  let lastReactionAt = 0;
  let lastActivity = Date.now();
  let nextLookAt = lastActivity + random(TIMINGS.lookAroundAfterMin, TIMINGS.lookAroundAfterMax);
  let started = false;
  let paused = false;
  let reducedOverride = null;
  let motionQuery = null;
  let lastInteractionNote = 0;

  function random(min, max) {
    return Math.round(min + Math.random() * Math.max(0, max - min));
  }

  function normalize(name) {
    var value = String(name || '').toLowerCase().trim();
    if (value === 'looking-around' || Object.hasOwn(EMOTIONS, value)) return value;
    return Object.hasOwn(LEGACY, value) ? LEGACY[value] : '';
  }

  function isEmotion(name) {
    return Boolean(normalize(name));
  }

  function reducedMotion() {
    if (reducedOverride !== null) return reducedOverride;
    return Boolean(motionQuery && motionQuery.matches);
  }

  function isSleeping() {
    return active.name === 'sleep';
  }

  function setVar(el, name, value, unit) {
    el.style.setProperty(name, value + (unit || ''));
  }

  function paint(el, name, immediate) {
    var spec = name === 'looking-around' ? LOOK : EMOTIONS[name];
    if (!spec) return;

    el.setAttribute('data-emotion', name);

    if (immediate) {
      el.style.setProperty('--sprite-transition', '0ms');
      requestAnimationFrame(function () {
        requestAnimationFrame(function () {
          el.style.removeProperty('--sprite-transition');
        });
      });
    }

    const left = spec.eyes || 'open';
    const right = spec.right || left;
    el.querySelector('.sprite-eye--left').innerHTML = EYES[left];
    el.querySelector('.sprite-eye--right').innerHTML = MIRRORED_EYES.has(right)
      ? `<g transform="scale(-1 1)">${EYES[right]}</g>`
      : EYES[right];
    el.querySelector('.sprite-mouth').innerHTML = MOUTHS[spec.mouth || 'smile'];
    el.querySelector('.sprite-accent').innerHTML = accentArt(spec);

    const poseName = spec.pose || 'rest';
    const pose = POSES[poseName] || POSES.rest;
    const legs = pose.legs || 'stand';
    if (el.getAttribute('data-legs') !== legs) {
      el.querySelector('.sprite-legs').innerHTML = LEGS[legs];
      el.setAttribute('data-legs', legs);
    }
    el.setAttribute('data-pose', poseName);
    ['l', 'r'].forEach(function (side) {
      const arm = pose[side];
      setVar(el, '--arm-' + side + '-a', arm[0], 'deg');
      setVar(el, '--arm-' + side + '-b', arm[1], 'deg');
      const holder = el.querySelector('.sprite-arm--' + side);
      holder.querySelector('.sprite-hand').innerHTML = HANDS[arm[2]] || '';
      holder.querySelector('.sprite-prop').innerHTML =
        spec.prop && pose.prop === side ? PROPS[spec.prop] || '' : '';
    });
    setVar(el, '--body-y', pose.y || 0, 'px');
    el.style.setProperty('--sprite-body', moodColor(spec.mood));
    setVar(el, '--head-tilt', spec.tilt || 0, 'deg');
    setVar(el, '--look-x', 0, 'px');
    setVar(el, '--look-y', 0, 'px');
  }

  function paintAll(name, immediate) {
    for (var i = 0; i < mounted.length; i++) paint(mounted[i], name, immediate);
  }

  function notify() {
    var state = getState();
    listeners.forEach(function (fn) {
      try { fn(state); } catch (e) { /* a preview bug must not break the widget */ }
    });
  }

  function clearActiveTimer() {
    if (activeTimer) {
      clearTimeout(activeTimer);
      activeTimer = null;
    }
  }

  function clearLook() {
    lookTimers.forEach(clearTimeout);
    lookTimers = [];
    mounted.forEach(function (el) {
      el.style.removeProperty('--look-x');
      el.style.removeProperty('--look-y');
    });
  }

  function setLook(x, y) {
    mounted.forEach(function (el) {
      el.style.setProperty('--look-x', x + 'px');
      el.style.setProperty('--look-y', y + 'px');
    });
  }

  function startLookSequence(duration) {
    clearLook();
    if (reducedMotion() || paused) return;

    var moves = [
      { x: -2.4, y: 0, wait: random(TIMINGS.lookMoveMin, TIMINGS.lookMoveMax) },
      { x: 0, y: 0, wait: random(TIMINGS.lookMoveMin * 0.55, TIMINGS.lookMoveMax * 0.6) },
      { x: 2.4, y: 0, wait: random(TIMINGS.lookMoveMin * 1.1, TIMINGS.lookMoveMax * 1.1) },
      { x: 0, y: -1.8, wait: random(TIMINGS.lookMoveMin, TIMINGS.lookMoveMax) },
      { x: -1.2, y: 1, wait: random(TIMINGS.lookMoveMin * 0.8, TIMINGS.lookMoveMax * 0.8) },
      { x: 0, y: 0, wait: random(TIMINGS.lookMoveMin * 0.55, TIMINGS.lookMoveMax * 0.55) },
    ];

    var elapsed = 0;
    var cursor = 0;

    function step() {
      if (active.name !== 'looking-around' || paused || reducedMotion()) {
        clearLook();
        return;
      }
      if (elapsed >= duration || cursor >= moves.length) {
        setLook(0, 0);
        return;
      }
      var move = moves[cursor++];
      setLook(move.x, move.y);
      elapsed += move.wait;
      lookTimers.push(setTimeout(step, move.wait));
    }

    step();
  }

  function playReaction(kind) {
    if (!kind || reducedMotion() || paused) return;
    var now = Date.now();
    if (now - lastReactionAt < 260) return;
    lastReactionAt = now;

    var cls = 'is-reacting-' + kind;
    if (reactionTimer) clearTimeout(reactionTimer);
    mounted.forEach(function (el) {
      el.classList.remove('is-reacting-excited', 'is-reacting-happy', 'is-reacting-proud');
      void el.offsetWidth;
      el.classList.add(cls);
    });

    var length = kind === 'happy' ? 460 : kind === 'proud' ? 720 : 680;
    reactionTimer = setTimeout(function () {
      mounted.forEach(function (el) {
        el.classList.remove('is-reacting-excited', 'is-reacting-happy', 'is-reacting-proud');
      });
      reactionTimer = null;
    }, length);
  }

  function renderActive(immediate) {
    var spec = EMOTIONS[active.name];
    paintAll(active.name, Boolean(immediate));

    if (active.name === 'sleep') {
      stopBlinking();
    } else if (active.name === 'looking-around') {
      startLookSequence(active.duration || TIMINGS.lookDurationMin);
    } else {
      clearLook();
    }

    if (spec && spec.reaction && !immediate) playReaction(spec.reaction);
    notify();
  }

  function restoreBase() {
    const wasSleeping = isSleeping();
    activeTimer = null;
    active = { name: base.name, priority: base.priority, persistent: true };
    renderActive(false);
    if (wasSleeping && !isSleeping()) {
      scheduleBlink(true);
      scheduleIdle();
    }
  }

  function setEmotion(name, options) {
    var normalized = normalize(name);
    if (!normalized) {
      console.warn('[Sprite] Unknown emotion:', name);
      return false;
    }

    var opts = options || {};
    var spec = normalized === 'looking-around' ? LOOK : EMOTIONS[normalized];
    var priority = opts.priority == null ? (spec.priority ?? 14) : Number(opts.priority);
    var force = Boolean(opts.force) || normalized === 'neutral';
    var currentPriority = active ? active.priority : -Infinity;

    if (!force && currentPriority > priority) return false;

    clearActiveTimer();

    var persistent = opts.persistent === true ||
      opts.duration === 0 ||
      (opts.duration == null && spec.persistent === true);

    var duration = opts.duration == null ? (spec.duration || 2200) : Number(opts.duration);
    if (persistent) duration = 0;

    var previous = active.name;
    active = {
      name: normalized,
      priority: priority,
      persistent: persistent,
      duration: persistent ? 0 : duration,
    };

    if (persistent) {
      base = { name: normalized, priority: priority };
    }

    renderActive(Boolean(opts.immediate));

    if (!persistent) {
      var token = ++transitionToken;
      var wait = Math.max(80, duration || spec.duration || 2200);
      activeTimer = setTimeout(function () {
        if (token !== transitionToken) return;
        restoreBase();
      }, wait);
    } else {
      transitionToken++;
    }

    if (normalized === 'sleep') {
      stopBlinking();
      clearIdleTimer();
    } else if (previous === 'sleep') {
      scheduleBlink(true);
      scheduleIdle();
    }

    return true;
  }

  function reset() {
    clearActiveTimer();
    active = { name: 'neutral', priority: 1, persistent: true };
    base = { name: 'neutral', priority: 1 };
    renderActive(false);
    scheduleBlink(true);
    scheduleIdle();
  }

  function wake() {
    if (!isSleeping()) {
      noteActivity();
      return;
    }
    clearActiveTimer();
    base = { name: 'neutral', priority: 1 };
    active = { name: 'neutral', priority: 1, persistent: true };
    paintAll('neutral', false);
    setEmotion('smiling', { duration: TIMINGS.wakeSmile, priority: 10, force: true });
    lastActivity = Date.now();
    nextLookAt = lastActivity + random(TIMINGS.lookAroundAfterMin, TIMINGS.lookAroundAfterMax);
    scheduleBlink(true);
    scheduleIdle();
    notify();
  }

  function sleep() {
    setEmotion('sleep', { persistent: true, force: true, priority: 0 });
    stopBlinking();
    clearIdleTimer();
  }

  function mountOne(el, register) {
    if (!el) return null;
    el.classList.add('sprite-character');

    if (!el.querySelector('.sprite-accent')) {
      el.innerHTML = faceHTML(el.getAttribute('data-sprite-crop'));
    }

    if (!el.hasAttribute('data-sprite-mounted')) {
      el.setAttribute('data-sprite-mounted', '');
      if (register) mounted.push(el);
    }

    ensureStarted();
    paint(el, active.name, true);
    return el;
  }

  function mount(el) {
    return mountOne(el, true);
  }

  function renderStandalone(el) {
    return mountOne(el, false);
  }

  function renderPreview(el, name) {
    var normalized = normalize(name);
    if (!normalized) return null;
    mountOne(el, false);
    paint(el, normalized, true);
    return el;
  }

  function mountAll(root) {
    var scope = root || document;
    if (!scope || !scope.querySelectorAll) return;
    var nodes = scope.querySelectorAll(
      '.sprite-character:not([data-sprite-mounted]):not([data-sprite-manual])'
    );
    for (var i = 0; i < nodes.length; i++) mountOne(nodes[i], true);
  }

  function flashBlink() {
    if (paused || reducedMotion() || isSleeping()) return;
    mounted.forEach(function (el) { el.classList.add('is-blinking'); });
    if (blinkOffTimer) clearTimeout(blinkOffTimer);
    blinkOffTimer = setTimeout(function () {
      mounted.forEach(function (el) { el.classList.remove('is-blinking'); });
    }, TIMINGS.blinkDuration);
  }

  function scheduleBlink(first) {
    if (blinkTimer) clearTimeout(blinkTimer);
    blinkTimer = null;
    if (!started || paused || reducedMotion() || isSleeping()) return;
    var delay = first
      ? random(TIMINGS.blinkFirstMin, TIMINGS.blinkFirstMax)
      : random(TIMINGS.blinkMin, TIMINGS.blinkMax);
    blinkTimer = setTimeout(function () { doBlink(false); }, delay);
  }

  function doBlink(second) {
    blinkTimer = null;
    if (paused || reducedMotion() || isSleeping()) {
      scheduleBlink();
      return;
    }

    flashBlink();

    if (!second && Math.random() < TIMINGS.doubleBlinkChance) {
      setTimeout(function () { doBlink(true); }, random(TIMINGS.doubleBlinkGapMin, TIMINGS.doubleBlinkGapMax));
    } else {
      scheduleBlink();
    }
  }

  function stopBlinking() {
    if (blinkTimer) clearTimeout(blinkTimer);
    blinkTimer = null;
    if (blinkOffTimer) clearTimeout(blinkOffTimer);
    blinkOffTimer = null;
    mounted.forEach(function (el) { el.classList.remove('is-blinking'); });
  }

  function playBlink(options) {
    var opts = options || {};
    if (paused || reducedMotion() || isSleeping()) return;
    if (blinkTimer) clearTimeout(blinkTimer);
    blinkTimer = null;
    flashBlink();
    if (opts.double) {
      setTimeout(function () { flashBlink(); }, random(TIMINGS.doubleBlinkGapMin, TIMINGS.doubleBlinkGapMax));
    }
    scheduleBlink();
  }

  function playLookAround() {
    setEmotion('looking-around', {
      force: true,
      duration: random(TIMINGS.lookDurationMin, TIMINGS.lookDurationMax),
      priority: 2,
    });
  }

  function clearIdleTimer() {
    if (idleTimer) clearTimeout(idleTimer);
    idleTimer = null;
  }

  function scheduleIdle() {
    clearIdleTimer();
    if (!started || paused || reducedMotion() || holds.size || isSleeping()) return;

    var now = Date.now();
    var sleepAt = lastActivity + TIMINGS.sleepAfter;
    var next = Math.min(nextLookAt, sleepAt);
    idleTimer = setTimeout(idleTick, Math.max(240, next - now));
  }

  function idleTick() {
    idleTimer = null;
    if (paused || reducedMotion() || holds.size || isSleeping()) return;

    var now = Date.now();
    var idleFor = now - lastActivity;

    if (idleFor >= TIMINGS.sleepAfter && active.priority <= 2) {
      sleep();
      return;
    }

    if (now >= nextLookAt) {
      if (active.priority <= 2) {
        setEmotion('looking-around', {
          force: true,
          duration: random(TIMINGS.lookDurationMin, TIMINGS.lookDurationMax),
          priority: 2,
        });
      }
      nextLookAt = now + random(TIMINGS.idleLookMin, TIMINGS.idleLookMax);
    }

    scheduleIdle();
  }

  function noteActivity() {
    lastActivity = Date.now();
    nextLookAt = lastActivity + random(TIMINGS.lookAroundAfterMin, TIMINGS.lookAroundAfterMax);
    if (active.name === 'looking-around') {
      clearActiveTimer();
      active = { name: base.name, priority: base.priority, persistent: true };
      renderActive(false);
    }
    if (isSleeping()) wake();
    scheduleIdle();
  }

  function onInteraction() {
    var now = Date.now();
    if (now - lastInteractionNote < 250) return;
    lastInteractionNote = now;
    noteActivity();
  }

  function hold(reason) {
    holds.add(reason || 'busy');
    clearIdleTimer();
  }

  function release(reason) {
    holds.delete(reason || 'busy');
    scheduleIdle();
  }

  function setPaused(value) {
    paused = Boolean(value);
    document.documentElement.classList.toggle('sprite-page-hidden', paused);
    if (paused) {
      stopBlinking();
      clearIdleTimer();
      clearLook();
    } else {
      scheduleBlink(true);
      scheduleIdle();
    }
  }

  function setReducedMotion(value) {
    reducedOverride = value == null ? null : Boolean(value);
    document.documentElement.classList.toggle('sprite-reduce-motion', reducedMotion());
    if (reducedMotion()) {
      stopBlinking();
      clearIdleTimer();
      clearLook();
      mounted.forEach(function (el) {
        el.classList.remove('is-reacting-excited', 'is-reacting-happy', 'is-reacting-proud');
      });
    } else {
      scheduleBlink(true);
      scheduleIdle();
    }
  }

  function setTalking(value) {
    mounted.forEach(function (el) {
      el.classList.toggle('is-talking', Boolean(value));
    });
  }

  function configure(partial) {
    Object.assign(TIMINGS, partial || {});
    nextLookAt = Date.now() + random(TIMINGS.lookAroundAfterMin, TIMINGS.lookAroundAfterMax);
    scheduleIdle();
    scheduleBlink();
    return Object.assign({}, TIMINGS);
  }

  function getState() {
    return {
      emotion: active.name,
      priority: active.priority,
      persistent: active.persistent,
      base: base.name,
      sleeping: isSleeping(),
      reducedMotion: reducedMotion(),
      paused: paused,
      idleIn: Math.max(0, lastActivity + TIMINGS.sleepAfter - Date.now()),
      nextLookIn: Math.max(0, nextLookAt - Date.now()),
      holds: Array.from(holds),
    };
  }

  function onChange(fn) {
    if (typeof fn !== 'function') return function () {};
    listeners.add(fn);
    fn(getState());
    return function () { listeners.delete(fn); };
  }

  function ensureStarted() {
    if (started) return;
    started = true;

    if (window.matchMedia) {
      motionQuery = window.matchMedia('(prefers-reduced-motion: reduce)');
      var onMotionChange = function () {
        if (reducedOverride === null) setReducedMotion(null);
      };
      if (motionQuery.addEventListener) motionQuery.addEventListener('change', onMotionChange);
      else if (motionQuery.addListener) motionQuery.addListener(onMotionChange);
      if (motionQuery.matches) document.documentElement.classList.add('sprite-reduce-motion');
    }

    ['pointerdown', 'keydown', 'touchstart', 'focusin'].forEach(function (eventName) {
      document.addEventListener(eventName, onInteraction, { passive: true, capture: true });
    });
    window.addEventListener('scroll', onInteraction, { passive: true });
    document.addEventListener('visibilitychange', function () {
      setPaused(document.hidden);
    });

    scheduleBlink(true);
    scheduleIdle();
  }

  /* Public controller. */
  return {
    setEmotion: setEmotion,
    reset: reset,
    returnToNeutral: reset,
    wake: wake,
    sleep: sleep,
    isSleeping: isSleeping,
    mount: mount,
    mountAll: mountAll,
    renderStandalone: renderStandalone,
    renderPreview: renderPreview,
    playBlink: playBlink,
    playLookAround: playLookAround,
    setTalking: setTalking,
    setPaused: setPaused,
    setReducedMotion: setReducedMotion,
    hold: hold,
    release: release,
    touch: noteActivity,
    configure: configure,
    getState: getState,
    onChange: onChange,
    normalize: normalize,
    isEmotion: isEmotion,
    reactions: ['excited', 'happy', 'proud'],
    emotions: Object.keys(EMOTIONS),
    timings: TIMINGS,
  };
})();

window.SpriteEmotion = SpriteEmotion;

/* ─────────────────────────────────────────────
   SpriteChat
   ───────────────────────────────────────────── */

const SpriteChat = (() => {
  'use strict';

  let isOpen = false;
  /* Voice output is intentionally UI-less until a good free voice model is
     chosen. The browser speech-synthesis path is kept below so the button can
     return without rebuilding it. */
  let ttsEnabled = false;
  let isRecording = false;
  let recognition = null;
  let pillRevealed = false;
  let apiWarned = false;

  const HISTORY_KEY = 'sprite-history-v1';
  const INTRO_KEY = 'sprite-intro-v1';

  /* Sprite's self-introduction. Site-agnostic on purpose: it promises only
     what the widget can do. Each beat is one message and one pose. */
  const DEFAULT_INTRO = [
    { emotion: 'waving', text: "Hi there. I'm Sprite." },
    { emotion: 'presenting', text: "I'm the first friendly face you'll meet here. I answer questions, explain how things work and help you find what you came for." },
    { emotion: 'directions', text: "You don't need the right words. Tell me what you're trying to do, and I'll point you the right way." },
    { emotion: 'welcoming', text: "And if something needs a real person, I'll show you exactly how to reach one. So, where shall we start?" },
  ];

  let introTimers = [];
  let introQueue = null;
  let pendingIntro = false;

  const pillTexts = (Array.isArray(SPRITE_CONFIG.pillTexts) && SPRITE_CONFIG.pillTexts.length)
    ? SPRITE_CONFIG.pillTexts.slice()
    : [
      "I'm Sprite. Need a hand?",
      'Ask me anything.',
      'Need directions?',
      'Looking for something?',
      'I know my way around here.',
    ];

  const icons = {
    mic: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="9" y="2" width="6" height="12" rx="3"/><path d="M5 10v1a7 7 0 0014 0v-1"/><path d="M12 18v3M8 21h8"/></svg>',
    send: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 19V5M5 12l7-7 7 7"/></svg>',
    chevron: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 9l6 6 6-6"/></svg>',
  };

  const WIDGET_HTML =
    '<button type="button" class="sprite-pill" id="spritePill" onclick="SpriteChat.open()"' +
      ' aria-expanded="false" aria-controls="spritePanel">' +
      '<div class="sprite-character" data-emotion="neutral" aria-hidden="true"></div>' +
      '<span class="pill-text">' + pillTexts.map(function (text, i) {
        return '<span class="pill-text__item' + (i === 0 ? ' is-active' : '') + '">' + escapeHtml(text) + '</span>';
      }).join('') + '</span>' +
      '<span class="visually-hidden">. Open the chat assistant</span>' +
    '</button>' +
    '<div class="sprite-panel" id="spritePanel" role="dialog" aria-label="Chat with Sprite">' +
      '<div class="panel-header">' +
        '<div class="panel-header__bar">' +
          '<div class="sprite-character panel-avatar" id="panelSprite" data-emotion="neutral" aria-hidden="true"></div>' +
          '<span class="sprite-name">Sprite</span>' +
          '<div class="sprite-status" id="spriteStatus" data-status="online" role="status" aria-live="polite" aria-label="Sprite is online">' +
            '<span class="status-dot"></span>' +
            '<span class="status-text">online</span>' +
          '</div>' +
          '<div class="panel-actions">' +
            '<button class="panel-icon panel-close" onclick="SpriteChat.close()" title="Close" aria-label="Close the chat">' + icons.chevron + '</button>' +
          '</div>' +
        '</div>' +
      '</div>' +
      '<div class="chat-viewport" id="chatViewport">' +
        '<div class="chat-area" id="chatArea"></div>' +
      '</div>' +
      /* One full-body Sprite stands beside his newest message. He waits here,
         hidden, until the first one arrives. */
      '<div class="sprite-guide-park" id="spriteGuidePark" hidden>' +
        '<div class="sprite-character sprite-guide" id="spriteGuide" aria-hidden="true"></div>' +
      '</div>' +
      '<div class="quick-chips" id="quickChips"></div>' +
      '<div class="composer">' +
        '<div class="composer-shell" id="composerShell">' +
          '<textarea class="chat-input" id="chatInput" rows="1" placeholder="Ask Sprite..." autocomplete="off" aria-label="Ask Sprite a question"></textarea>' +
          '<button class="input-btn mic-btn" id="micBtn" onclick="SpriteChat.toggleMic()" title="Voice input" aria-label="Voice input">' + icons.mic + '</button>' +
          '<button class="input-btn send-btn" onclick="SpriteChat.send()" title="Send" aria-label="Send message">' + icons.send + '</button>' +
        '</div>' +
      '</div>' +
    '</div>';

  // Sprite's name in the header bar is set in Oi. Load it once, unless the
  // host page already links it.
  var NAME_FONT_URL = 'https://fonts.googleapis.com/css2?family=Oi&display=swap';

  function loadNameFont() {
    if (document.querySelector('link[href*="family=Oi"]')) return;
    var link = document.createElement('link');
    link.rel = 'stylesheet';
    link.href = NAME_FONT_URL;
    document.head.appendChild(link);
  }

  function injectWidget() {
    if (document.getElementById('sprite-widget')) return;
    loadNameFont();
    var root = document.createElement('div');
    root.id = 'sprite-widget';
    root.innerHTML = WIDGET_HTML;
    document.body.appendChild(root);
  }

  /* ── Conversation history (survives page navigation) ── */

  function loadHistory() {
    try {
      var raw = sessionStorage.getItem(HISTORY_KEY);
      var h = raw ? JSON.parse(raw) : [];
      return Array.isArray(h) ? h : [];
    } catch (e) { return []; }
  }

  function saveHistory(history) {
    try {
      sessionStorage.setItem(HISTORY_KEY, JSON.stringify(history.slice(-SPRITE_CONFIG.maxHistory)));
    } catch (e) { /* storage unavailable: chat still works, just not across pages */ }
  }

  function pushHistory(role, content) {
    var h = loadHistory();
    h.push({ role: role, content: String(content).slice(0, 1000) });
    saveHistory(h);
  }

  /* ── Status ── */

  function setStatus(status) {
    var el = document.getElementById('spriteStatus');
    if (!el) return;
    el.setAttribute('data-status', status);
    var labels = { online: 'Online', waiting: 'Waiting', offline: 'Offline' };
    var label = labels[status] || status;
    el.setAttribute('aria-label', 'Sprite is ' + label.toLowerCase());
    var text = el.querySelector('.status-text');
    if (text) text.textContent = label.toLowerCase();
  }

  /* ── Page awareness ── */

  function currentPage() {
    return {
      path: window.location.pathname,
      title: (document.title || '').slice(0, 120),
    };
  }

  function pageChips() {
    if (Array.isArray(SPRITE_CONFIG.chips) && SPRITE_CONFIG.chips.length) {
      return SPRITE_CONFIG.chips.slice();
    }
    var p = window.location.pathname;
    if (p.indexOf('/services') === 0) return ["What's the process?", 'Pricing', 'Start a project'];
    if (p.indexOf('/shop') === 0) return ['When does the shop open?', "What's coming?", 'Services'];
    if (p.indexOf('/labs') === 0) return ['What can the tools do?', 'Services', 'Tell me a joke'];
    if (p.indexOf('/about') === 0) return ['What do you do?', 'Show me work', 'Start a project'];
    if (p.indexOf('/contact') === 0) return ['Pricing', 'How long do projects take?', 'Show me work'];
    if (p.indexOf('/work') === 0 || p.indexOf('/sprite') === 0 || p.indexOf('/kilimo-pal') === 0 ||
        p.indexOf('/essential-watch') === 0 || p.indexOf('/rev-log') === 0)
      return ['Tell me about the projects', 'Services', 'Start a project'];
    if (p.indexOf('/blog') === 0) return ['What do you do?', 'Show me work', 'Start a project'];
    return ['Services', 'Work', 'Pricing', 'Tell me a joke'];
  }

  /* ── Dialogues (offline fallback engine) ── */

  const dialogues = {
    greeting: {
      patterns: [/^(hey|hello|hi|howdy|yo|sup|hiya|hola|greetings)\b/i],
      responses: [
        { text: "Hey there! I'm Sprite, your guide around this site. What are you looking for?", emotion: 'waving' },
        { text: 'Hello! Nice to meet you. I know every corner of this site. Try me!', emotion: 'welcoming' },
        { text: "Hi! I'm basically the concierge here. Where can I point you?", emotion: 'waving' },
        { text: "Yo! What's good? Need help finding something?", emotion: 'waving' },
      ],
    },
    agreement: {
      patterns: [/\b(you('| a)?re right|you were right|i was wrong|fair enough|i stand corrected|my mistake|my bad|i apologise|i apologize)\b/i],
      responses: [
        { text: "I knew it. I'll be insufferable for the next two minutes.", emotion: 'smug-proud' },
        { text: 'Correct. I shall add this to my very small trophy cabinet.', emotion: 'smug-proud' },
        { text: "Told you. But I'm gracious about it. Mostly.", emotion: 'smug-proud' },
      ],
    },
    studio: {
      patterns: [/\b(beben|this (site|studio|company|place)|the studio|what is this)\b/i],
      responses: [
        { text: "Beben Design is a design-led digital product studio in Westlands, Nairobi. Research first, pixels second: UX research, UI design, brand identity, and front-end builds. Get the full picture at <span class='nav-link-inline' onclick=\"SpriteChat.navigateTo('services')\">Services</span> or see the <span class='nav-link-inline' onclick=\"SpriteChat.navigateTo('work')\">Work</span>.", emotion: 'happy' },
        { text: "You're at the home of Beben Design, a small studio that puts design logic before the first line of code. Websites, brands, UX research, product strategy. Want to <span class='nav-link-inline' onclick=\"SpriteChat.navigateTo('contact')\">start a conversation</span>?", emotion: 'happy' },
      ],
    },
    services: {
      patterns: [/\b(services?|what do you (do|offer)|capabilities|help with)\b/i],
      responses: [
        { text: "Five of them! Brand identity, UX research, UI design and component systems, digital strategy, and migration and rebuild for a site that has grown out of shape. Want me to take you to the <span class='nav-link-inline' onclick=\"SpriteChat.navigateTo('services')\">Services page</span>?", emotion: 'excited' },
        { text: "Great question! Everything from brand identity to front-end builds, plus HMI work for hardware and AI integration where it earns its place. Full list at <span class='nav-link-inline' onclick=\"SpriteChat.navigateTo('services')\">Services</span>!", emotion: 'happy' },
      ],
    },
    work: {
      patterns: [/\b(work|portfolio|projects?|case stud|showcase|examples?)\b/i],
      responses: [
        { text: "'Thinking in pixels' is where the real stuff lives: Sprite (that's me), Beben Arcade, and Codex, each showing the decisions rather than the renders. Let me take you to <span class='nav-link-inline' onclick=\"SpriteChat.navigateTo('work')\">Work</span>!", emotion: 'pointing' },
        { text: "Want to see some work? Every project shows its working, including what got rejected. Jump to <span class='nav-link-inline' onclick=\"SpriteChat.navigateTo('work')\">Thinking in pixels</span>!", emotion: 'happy' },
      ],
    },
    contact: {
      patterns: [/\b(contact|reach|email|talk|hire|get in touch|start|project)\b/i],
      responses: [
        { text: "Love the enthusiasm! Head to <span class='nav-link-inline' onclick=\"SpriteChat.navigateTo('contact')\">Contact</span> or just email hello.beben.design@gmail.com. Just a real conversation about the problem.", emotion: 'pointing' },
        { text: "Ready to chat? There's a project form on the <span class='nav-link-inline' onclick=\"SpriteChat.navigateTo('contact')\">Contact page</span>. It goes straight to the person who builds the thing!", emotion: 'directions' },
      ],
    },
    pricing: {
      patterns: [/\b(price|pricing|cost|how much|budget|afford|expensive|cheap|rate)\b/i],
      responses: [
        { text: "Websites start at $250 USD, brand identity starts at $250, and product and UX design is quoted after a discovery call. Fixed prices, no hourly billing. Want to <span class='nav-link-inline' onclick=\"SpriteChat.navigateTo('contact')\">talk it through</span>?", emotion: 'presenting' },
        { text: "Prices are in USD and fixed. A standard project is 20 business days; a 10-business-day sprint is +$100. Larger scopes get a line-item quote. Best to <span class='nav-link-inline' onclick=\"SpriteChat.navigateTo('contact')\">get in touch</span> for a real number!", emotion: 'presenting' },
      ],
    },
    about: {
      patterns: [/\b(who are you|what are you|about you|your name|sprite|tell me about)\b/i],
      responses: [
        { text: "I'm Sprite! The first friendly face you meet on beben.design. I answer questions, explain how things work and point you to the right page. And when something needs a real person, I'll show you how to reach one.", emotion: 'presenting' },
        { text: "I'm Sprite, this site's guide. Ask me something, even roughly, and I'll find the answer or the page that has it. My colour changes with my mood, in case you were wondering.", emotion: 'welcoming' },
      ],
    },
    process: {
      patterns: [/\b(process|how (do you|does it) work|workflow|methodology|steps)\b/i],
      responses: [
        { text: "Four stages, one person: Research, Structure, Visual, then Build. Standard delivery is 20 business days, or a 10-business-day sprint for +$100. Want to see it? <span class='nav-link-inline' onclick=\"SpriteChat.navigateTo('process')\">Jump to Process</span>!", emotion: 'presenting' },
      ],
    },
    tools: {
      patterns: [/\b(tools?|framework|tech|stack|react|html|css|framer|wordpress)\b/i],
      responses: [
        { text: "Two answers! I build with HTML/CSS, React, Python and a little Rust, and I work in WordPress or Framer when a project needs it. And there are seven free browser <span class='nav-link-inline' onclick=\"SpriteChat.navigateTo('labs')\">tools in Labs</span>: QR codes, EXIF cleaning, checksums, text diff, contrast, dithering and Does It Fit?. Each free tool downloads as a single file that works offline forever.", emotion: 'happy' },
      ],
    },
    shop: {
      patterns: [/\b(shop|store|buy|products?|templates?|ui kits?)\b/i],
      responses: [
        { text: "The <span class='nav-link-inline' onclick=\"SpriteChat.navigateTo('shop')\">Shop</span> is coming soon: digital design assets first, then a small physical range. Join the waitlist and you get access 48 hours before everyone else.", emotion: 'excited' },
      ],
    },
    faq: {
      patterns: [/\b(faq|frequently asked|questions?|common)\b/i],
      responses: [
        { text: "There's a whole FAQ section with answers on pricing, startups, redesigns, and AI usage. <span class='nav-link-inline' onclick=\"SpriteChat.navigateTo('faq')\">Jump to FAQ</span>!", emotion: 'happy' },
      ],
    },
    badJoke: {
      patterns: [/\b(why did the (chicken|developer|designer|man|woman)|knock knock|what do you call (a|an)|a (man|woman|developer|designer|front-end dev) walks into|dad joke)\b/i],
      responses: [
        { text: 'That was a crime against comedy. I respect the commitment.', emotion: 'unimpressed' },
        { text: 'I have seen better jokes in a 404 page.', emotion: 'unimpressed' },
        { text: "I'm not angry. I'm just disappointed.", emotion: 'unimpressed' },
      ],
    },
    joke: {
      patterns: [/\b(joke|funny|laugh|humor|make me laugh|tell me a)\b/i],
      responses: [
        { text: "Why do designers love dark mode? Because they've already been through enough light!", emotion: 'excited', chips: ['Tell another!', 'Back to business'] },
        { text: 'How many designers does it take to change a lightbulb? Does it HAVE to be a lightbulb?', emotion: 'smiling', chips: ['One more!', 'Okay okay'] },
        { text: 'A front-end dev walks into a bar, but the padding is off so they stand 40px to the left.', emotion: 'smiling', chips: ['Another!', "You're ridiculous"] },
        { text: 'CSS is like dating. Nothing works until you use !important.', emotion: 'smiling' },
      ],
    },
    dance: {
      patterns: [/\b(dance|party|celebrate|move|groove|boogie)\b/i],
      responses: [
        { text: 'You asked for it!', emotion: 'excited' },
        { text: 'DANCE BREAK!', emotion: 'excited' },
      ],
    },
    cheeky: {
      patterns: [/\b(you('| a)?re (just|only) (a|an)|do you even|bet you|you('| a)?re hiding|are you lying|sus\b|suspicious)\b/i],
      responses: [
        { text: "Cheeky. I'm watching you.", emotion: 'suspicious' },
        { text: 'I have my eye on you. Both of them, actually.', emotion: 'suspicious' },
        { text: 'Bold accusation from someone who still needs directions.', emotion: 'suspicious' },
      ],
    },
    hostile: {
      patterns: [/\b(you('| a)?re (useless|stupid|the worst)|i hate you|shut up|stupid (bot|sprite)|you suck)\b/i],
      responses: [
        { text: "That one landed a bit sharp. I'm still here if you need a hand.", emotion: 'sad' },
        { text: 'Ouch. Triangles have feelings too.', emotion: 'sad' },
      ],
    },
    secret: {
      patterns: [/\b(secret|easter egg|hidden|surprise|magic)\b/i],
      responses: [
        { text: "Ooh, you found me out! Here's a secret: try saying 'dance' and watch what happens...", emotion: 'curious' },
        { text: "Psst... the best secret about this site? I put as much thought into things you'll never see as the things you will. Now THAT'S craft.", emotion: 'curious' },
      ],
    },
    thanks: {
      patterns: [/\b(thanks?|thank you|thx|cheers|appreciate|helpful)\b/i],
      responses: [
        { text: 'You are welcome! That made my day.', emotion: 'happy' },
        { text: "Happy to help! I'll be right here if you need me. Just click the pill!", emotion: 'success' },
      ],
    },
    goodbye: {
      patterns: [/\b(bye|goodbye|see ya|later|cya|gotta go|peace)\b/i],
      responses: [
        { text: "See you around! I'll be standing right down here if you need me.", emotion: 'waving' },
        { text: "Later! Come back anytime. I'll keep the lights on.", emotion: 'waving' },
      ],
    },
    startup: {
      patterns: [/\b(startup|early.?stage|mvp|launch|new company|founder)\b/i],
      responses: [
        { text: 'Startups are a sweet spot here! I help scope the smallest version that still looks and works like a serious product. Want to <span class="nav-link-inline" onclick="SpriteChat.navigateTo(\'contact\')">start a conversation</span>?', emotion: 'excited' },
      ],
    },
    redesign: {
      patterns: [/\b(redesign|rebuild|revamp|update|refresh|redo|improve)\b/i],
      responses: [
        { text: "Absolutely! I start with a UX audit to find what's actually broken, then scope the redesign from the findings. Want to <span class='nav-link-inline' onclick=\"SpriteChat.navigateTo('contact')\">discuss your project</span>?", emotion: 'happy' },
      ],
    },
    nairobi: {
      patterns: [/\b(nairobi|kenya|location|where|based|africa)\b/i],
      responses: [
        { text: "I'm based in Westlands, Nairobi -- coordinates 1 deg 16'S 36 deg 48'E to be exact! I work with teams globally.", emotion: 'location' },
      ],
    },
    bored: {
      patterns: [/\b(bored|boring|meh|whatever|nothing|idk|dunno)\b/i],
      responses: [
        { text: 'Bored? Let me fix that. Ask me for a joke, a secret, or dare me to dance.', emotion: 'unimpressed', chips: ['Tell me a joke', 'Got any secrets?', 'Dance!'] },
        { text: 'I feel that. How about I show you something cool? The case studies are pretty interesting.', emotion: 'unimpressed', chips: ['Show me work', 'Tell me a joke'] },
      ],
    },
    frustration: {
      patterns: [/\b(frustrated|can't find|where is|lost|confused|stuck|help me)\b/i],
      responses: [
        { text: "No worries, I've got you. Tell me what you're looking for and I'll point you right to it.", emotion: 'directions', chips: ['Services', 'Work', 'Contact', 'Pricing'] },
        { text: "I can see you're trying to find something. Here are the main sections. Which one?", emotion: 'directions', chips: ['Services', 'Portfolio', 'Get in touch'] },
      ],
    },
    compliment: {
      patterns: [/\b(cute|adorable|cool|awesome|great site|love this|beautiful|nice design)\b/i],
      responses: [
        { text: "Aw, thank you! I'll take that. There's a lot of heart in this one.", emotion: 'happy' },
        { text: 'You just made my day! There is a lot of care in the details here.', emotion: 'happy' },
      ],
    },
    demo: {
      patterns: [/\b(demo|live|preview|engagement|running)\b/i],
      responses: [
        { text: 'There is a live-style preview of how a project moves through research, iteration, and build. <span class="nav-link-inline" onclick="SpriteChat.navigateTo(\'demo\')">Check it out</span>!', emotion: 'excited' },
      ],
    },
    industries: {
      patterns: [/\b(industr|ecommerce|automotive|healthcare|real estate|retail|agriculture)\b/i],
      responses: [
        { text: 'I work with businesses across sectors, from retail and hospitality to agriculture and software. The best place to start is <span class="nav-link-inline" onclick="SpriteChat.navigateTo(\'services\')">Services</span>.', emotion: 'happy' },
      ],
    },
  };

  const fallbacks = [
    { text: "Hmm, I'm not sure about that one! But I can help you find Services, Work, Contact info, or Pricing. What sounds good?", emotion: 'confused', chips: ['Services', 'Work', 'Contact', 'Pricing'] },
    { text: "That's a great question, but it's a bit outside my training data! Try asking about my services, work, or how to get in touch.", emotion: 'curious', chips: ['What do you offer?', 'Show me work', 'Get in touch'] },
    { text: "I wish I knew! I'm best at navigating this site and answering questions about the work. Want to try one of these?", emotion: 'curious', chips: ['Services', 'Portfolio', 'Pricing', 'Contact'] },
  ];

  /* ── Init ── */

  function updateChatFade() {
    var viewport = document.getElementById('chatViewport');
    var area = document.getElementById('chatArea');
    if (!viewport || !area) return;
    var top = area.scrollTop > 4;
    var bottom = area.scrollTop + area.clientHeight < area.scrollHeight - 4;
    viewport.classList.toggle('has-top-fade', top);
    viewport.classList.toggle('has-bottom-fade', bottom);
  }

  function init() {
    if (document.documentElement.hasAttribute('data-sprite-playground')) {
      SpriteEmotion.mountAll();
      return;
    }

    injectWidget();
    SpriteEmotion.mountAll();

    var input = document.getElementById('chatInput');
    if (!input) return;

    input.addEventListener('keydown', function (e) {
      if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
        e.preventDefault();
        send();
      }
    });
    input.addEventListener('input', autoGrow);

    document.addEventListener('keydown', function (e) {
      if ((e.key === 'Escape' || e.key === 'Esc') && isOpen) {
        e.preventDefault();
        close();
      }
    });

    var chatArea = document.getElementById('chatArea');
    if (chatArea) chatArea.addEventListener('scroll', updateChatFade, { passive: true });
    window.addEventListener('resize', updateChatFade);

    if (!('webkitSpeechRecognition' in window) && !('SpeechRecognition' in window)) {
      var mic = document.getElementById('micBtn');
      if (mic) mic.style.display = 'none';
    }

    rotatePillText();
    initPillHover();
    initScrollTrigger();
    autoGrow();
    requestAnimationFrame(updateChatFade);
  }

  /* ── Scroll Trigger ── */

  function initScrollTrigger() {
    var triggerSection = document.getElementById('services') || document.querySelector('.section--soft');
    if (!triggerSection) { revealPill(); return; }
    var observer = new IntersectionObserver(function (entries) {
      for (var i = 0; i < entries.length; i++) {
        if (entries[i].isIntersecting && !pillRevealed) {
          revealPill();
          observer.disconnect();
        }
      }
    }, { threshold: 0.3 });
    observer.observe(triggerSection);
  }

  function revealPill() {
    pillRevealed = true;
    var pill = document.getElementById('spritePill');
    if (pill) pill.classList.add('visible');
    /* Say hello as he arrives. A brief, low-priority wave: anything the
       visitor does next takes over. */
    setTimeout(function () {
      if (!isOpen && !SpriteEmotion.isSleeping()) {
        SpriteEmotion.setEmotion('waving', { duration: 2400, priority: 6 });
      }
    }, 700);
  }

  /* ── Pill hover ── */

  /* A mouse over Sprite (on the pill, on the panel header or beside the
     replies) gets a wave to go with the CSS hop; a sleeping Sprite wakes up
     instead. The wave is low priority, so it never interrupts him typing or
     thinking. Touch has no hover, so it is left alone. */
  function initPillHover() {
    var lastWave = 0;
    var targets = document.querySelectorAll(
      '#spritePill .sprite-character, #panelSprite, #spriteGuide');
    Array.prototype.forEach.call(targets, function (sprite) {
      sprite.addEventListener('pointerenter', function (e) {
        if (e.pointerType !== 'mouse') return;
        if (SpriteEmotion.isSleeping()) { SpriteEmotion.wake(); return; }
        var now = Date.now();
        if (now - lastWave < 1500) return;
        lastWave = now;
        SpriteEmotion.setEmotion('waving', { duration: 1800, priority: 6 });
      });
    });
  }

  /* ── Pill Text ── */

  function rotatePillText() {
    var idx = 0;
    if (pillTexts.length < 2) return;
    setInterval(function () {
      if (document.hidden || isOpen) return;
      var items = document.querySelectorAll('#sprite-widget .pill-text__item');
      if (items.length < 2) return;
      var leaving = items[idx];
      idx = (idx + 1) % items.length;
      leaving.classList.remove('is-active');
      leaving.classList.add('is-leaving');
      items[idx].classList.add('is-active');
      setTimeout(function () { leaving.classList.remove('is-leaving'); }, 340);
    }, 5000);
  }

  /* ── Panel ── */

  var morphTimer = null;

  /* Clip the closed panel to the pill's rectangle, measured now, so opening
     grows out of the pill and closing shrinks back into it. */
  function aimMorph(panel, launcher) {
    if (!panel || !launcher) return;
    var p = panel.getBoundingClientRect();
    var l = launcher.getBoundingClientRect();
    if (!l.width || !p.width) return;
    var px = function (n) { return Math.round(n * 10) / 10 + 'px'; };
    panel.style.setProperty('--sw-from', 'inset(' +
      px(l.top - p.top) + ' ' + px(p.right - l.right) + ' ' +
      px(p.bottom - l.bottom) + ' ' + px(l.left - p.left) +
      ' round ' + px(l.height / 2) + ')');
  }

  function open() {
    isOpen = true;
    SpriteEmotion.hold('panel');
    SpriteEmotion.wake();
    clearTimeout(morphTimer);
    var launcher = document.getElementById('spritePill');
    var panel = document.getElementById('spritePanel');
    if (panel) {
      // Re-aim without animating the closed panel, then grow.
      panel.style.transition = 'none';
      aimMorph(panel, launcher);
      void panel.offsetWidth;
      panel.style.transition = '';
      panel.classList.add('open');
      morphTimer = setTimeout(function () {
        if (isOpen) panel.classList.add('is-settled');
      }, 480);
    }
    if (launcher) {
      launcher.setAttribute('aria-expanded', 'true');
      launcher.classList.add('is-behind');
    }

    var area = document.getElementById('chatArea');
    var wantsIntro = pendingIntro;
    pendingIntro = false;
    if (area && area.children.length === 0) {
      var history = loadHistory();
      if (history.length > 0) {
        history.forEach(function (m) {
          if (m.role === 'user') addMessage(escapeHtml(m.content), 'user', true);
          else addMessage(renderSpriteText(m.content), 'sprite', true);
        });
        SpriteChat.setEmotion('happy', { duration: SPRITE_CONFIG.ui.open, force: true });
      } else if (!wantsIntro && (introSeen() || !introBeats())) {
        SpriteChat.setEmotion('waving', { duration: SPRITE_CONFIG.ui.greeting, force: true });
        addMessage(
          SPRITE_CONFIG.greeting ||
            "Hey there, I'm Sprite. Ask me anything, even roughly, or pick a topic below.",
          'sprite', true
        );
        showChips(pageChips());
      } else {
        wantsIntro = true;
      }
    }
    if (wantsIntro) startIntro();

    if (window.matchMedia('(hover: hover) and (pointer: fine)').matches) {
      setTimeout(function () {
        var input = document.getElementById('chatInput');
        if (input) input.focus();
      }, 350);
    }

    requestAnimationFrame(updateChatFade);
  }

  function close() {
    /* Closing mid-introduction posts the rest at once, so the next open
       shows the whole script rather than half of it. */
    if (introQueue) finishIntro(true);
    isOpen = false;
    var panel = document.getElementById('spritePanel');
    var restoreFocus = Boolean(panel && panel.contains(document.activeElement));
    var launcher = document.getElementById('spritePill');
    clearTimeout(morphTimer);
    if (panel) {
      // Put the clip back on (from none it cannot animate), aim it at the
      // pill, then shrink into it.
      panel.style.transition = 'none';
      panel.classList.remove('is-settled');
      aimMorph(panel, launcher);
      void panel.offsetWidth;
      panel.style.transition = '';
      panel.classList.remove('open');
    }
    if (launcher) launcher.setAttribute('aria-expanded', 'false');
    SpriteEmotion.touch();
    SpriteEmotion.release('panel');
    // The pill fades back in as the panel lands on it.
    morphTimer = setTimeout(function () {
      if (!launcher || isOpen) return;
      launcher.classList.remove('is-behind');
      launcher.classList.add('visible');
      if (restoreFocus || document.activeElement === document.body) launcher.focus();
    }, 220);
  }

  /* ── Messages ── */

  function addMessage(text, sender, isHtml) {
    var area = document.getElementById('chatArea');
    if (!area) return;
    var msg = document.createElement('div');
    msg.className = 'chat-msg ' + sender;
    var content = isHtml ? text : escapeHtml(text);
    msg.innerHTML = (sender === 'sprite' ? '<div class="msg-guide-slot"></div>' : '') +
      '<div class="msg-bubble">' + content + '</div>';
    area.appendChild(msg);
    if (sender === 'sprite') placeGuide(msg.querySelector('.msg-guide-slot'));
    area.scrollTop = area.scrollHeight;
    requestAnimationFrame(updateChatFade);
  }

  /* ── Guide: the full-body Sprite beside the newest reply ── */

  function placeGuide(slot) {
    var guide = document.getElementById('spriteGuide');
    if (guide && slot) slot.appendChild(guide);
  }

  /* Before a row that holds him is removed, step back to the previous reply,
     or out of sight if there is none. */
  function parkGuide() {
    var guide = document.getElementById('spriteGuide');
    if (!guide) return;
    var slots = document.querySelectorAll('#chatArea .chat-msg.sprite:not(#typingIndicator) .msg-guide-slot');
    var last = slots[slots.length - 1];
    var home = last || document.getElementById('spriteGuidePark');
    if (home) home.appendChild(guide);
  }

  /* ── Introduction ── */

  function introBeats() {
    if (SPRITE_CONFIG.intro === false) return null;
    var beats = (Array.isArray(SPRITE_CONFIG.intro) && SPRITE_CONFIG.intro.length)
      ? SPRITE_CONFIG.intro
      : DEFAULT_INTRO;
    beats = beats.filter(function (beat) { return beat && beat.text; });
    return beats.length ? beats : null;
  }

  function introSeen() {
    try { return localStorage.getItem(INTRO_KEY) === '1'; } catch (e) { return false; }
  }

  function markIntroSeen() {
    try { localStorage.setItem(INTRO_KEY, '1'); } catch (e) { /* plays again next time */ }
  }

  function clearIntroTimers() {
    introTimers.forEach(clearTimeout);
    introTimers = [];
  }

  /* Intro text is site-authored, like the greeting, so it may hold inline
     HTML. The last beat settles back to neutral sooner. */
  function postBeat(beat, last) {
    SpriteChat.setEmotion(beat.emotion || 'happy', {
      duration: last ? SPRITE_CONFIG.ui.greeting : (SPRITE_CONFIG.ui.intro || 4000),
      force: true,
    });
    addMessage(String(beat.text), 'sprite', true);
  }

  function startIntro() {
    var beats = introBeats();
    if (!beats) return false;
    cancelIntro();
    markIntroSeen();
    var chips = document.getElementById('quickChips');
    if (chips) chips.innerHTML = '';
    introQueue = beats.slice();
    if (SpriteEmotion.getState().reducedMotion) {
      finishIntro(true);
      return true;
    }
    nextBeat();
    return true;
  }

  /* One beat: a typing pause sized to the line, the message with its pose,
     then a short reading pause before the next. */
  function nextBeat() {
    if (!introQueue) return;
    if (!introQueue.length) {
      finishIntro(false);
      return;
    }
    var beat = introQueue[0];
    showTyping({ keepFace: true });
    var wait = Math.min(1300, 520 + String(beat.text).length * 6);
    introTimers.push(setTimeout(function () {
      if (!introQueue) return;
      introQueue.shift();
      hideTyping();
      postBeat(beat, introQueue.length === 0);
      introTimers.push(setTimeout(nextBeat, introQueue.length ? 700 : 0));
    }, wait));
  }

  /* flush posts any beats not yet shown, all at once. */
  function finishIntro(flush) {
    var rest = introQueue || [];
    clearIntroTimers();
    introQueue = null;
    if (document.getElementById('typingIndicator')) hideTyping();
    if (flush) {
      rest.forEach(function (beat, i) { postBeat(beat, i === rest.length - 1); });
    }
    showChips(pageChips());
  }

  /* The visitor spoke first: drop what is left of the script. */
  function cancelIntro() {
    if (!introQueue) return;
    clearIntroTimers();
    introQueue = null;
    if (document.getElementById('typingIndicator')) hideTyping();
  }

  function playIntro() {
    if (!introBeats()) return false;
    if (!isOpen) {
      pendingIntro = true;
      open();
      return true;
    }
    return startIntro();
  }

  function escapeHtml(str) {
    var div = document.createElement('div');
    div.textContent = str;
    return div.innerHTML;
  }

  function isAllowedUrl(url) {
    if (/^\//.test(url)) return true;
    if (/^#[\w-]*$/.test(url)) return true;
    if (/^https:\/\/(www\.)?beben\.design(\/|$)/i.test(url)) return true;
    if (/^https:\/\/wa\.me\/\d+$/i.test(url)) return true;
    if (/^mailto:[^\s"<>]+$/i.test(url)) return true;
    if (/^tel:\+?[\d\s]+$/i.test(url)) return true;
    var hosts = SPRITE_CONFIG.linkHosts || [];
    for (var i = 0; i < hosts.length; i++) {
      var host = String(hosts[i]).replace(/\/+$/, '');
      if (!host) continue;
      if (url.indexOf(host) !== 0) continue;
      var next = url.charAt(host.length);
      if (!next || next === '/' || next === '?' || next === '#') return true;
    }
    return false;
  }

  function isExternalUrl(url) {
    if (!/^https?:\/\//i.test(url)) return false;
    return url.indexOf(window.location.origin + '/') !== 0;
  }

  function renderInline(text) {
    text = text.replace(/\*\*([^*]{1,160})\*\*/g, '<strong>$1</strong>');

    text = text.replace(/\[([^\]]{1,80})\]\(([^)\s]{1,200})\)/g, function (m, label, url) {
      if (!isAllowedUrl(url)) return label;
      var external = isExternalUrl(url);
      return '<a class="nav-link-inline" href="' + url + '"' +
        (external ? ' target="_blank" rel="noopener"' : '') + '>' + label + '</a>';
    });

    text = text.replace(/(^|\s)(\/(?:services(?:\/[a-z-]+)?|blog(?:\/[a-z0-9-]+)?|tools|shop|work|contact|sprite|codex|beben-arcade|games|kilimo-pal|essential-watch|rev-log|qr-code-generator|contrast-grid|dither-machine|character-counter|legal|privacy|credits)\/)(?=[\s.,!?)]|$)/g,
      '$1<a class="nav-link-inline" href="$2">$2</a>');

    text = text.replace(/(^|\s)(https:\/\/wa\.me\/\d+)(?=[\s.,!?)]|$)/g,
      '$1<a class="nav-link-inline" href="$2" target="_blank" rel="noopener">WhatsApp</a>');

    return text;
  }

  function renderSpriteText(raw) {
    var text = escapeHtml(String(raw));
    var lines = text.split('\n');
    var blocks = [];
    var paragraph = [];
    var list = null;

    function flushParagraph() {
      if (!paragraph.length) return;
      blocks.push(paragraph.join('<br>'));
      paragraph = [];
    }

    function closeList() {
      if (list) {
        blocks.push('<ul>' + list.join('') + '</ul>');
        list = null;
      }
    }

    lines.forEach(function (line) {
      var bullet = line.match(/^\s*[-*]\s+(.+)$/);
      if (bullet) {
        flushParagraph();
        if (!list) list = [];
        list.push('<li>' + renderInline(bullet[1]) + '</li>');
        return;
      }
      closeList();
      if (!line.trim()) {
        flushParagraph();
      } else {
        paragraph.push(renderInline(line));
      }
    });

    flushParagraph();
    closeList();
    return blocks.join('');
  }

  function showTyping(options) {
    var opts = options || {};
    setStatus('waiting');
    SpriteEmotion.hold('busy');
    var area = document.getElementById('chatArea');
    if (!area) return;
    var indicator = document.createElement('div');
    indicator.className = 'chat-msg sprite';
    indicator.id = 'typingIndicator';
    indicator.innerHTML =
      '<div class="msg-guide-slot"></div>' +
      '<div class="msg-bubble typing-indicator" aria-label="Sprite is typing">' +
        '<div class="typing-dot"></div><div class="typing-dot"></div><div class="typing-dot"></div>' +
      '</div>';
    area.appendChild(indicator);
    placeGuide(indicator.querySelector('.msg-guide-slot'));
    area.scrollTop = area.scrollHeight;
    requestAnimationFrame(updateChatFade);
    if (!opts.keepFace) {
      SpriteChat.setEmotion('typing', { duration: SPRITE_CONFIG.ui.typing, priority: 8, force: true });
    }
  }

  function hideTyping() {
    var el = document.getElementById('typingIndicator');
    if (el) {
      parkGuide();
      el.remove();
    }
    setStatus('online');
    SpriteEmotion.release('busy');
    requestAnimationFrame(updateChatFade);
  }

  function showChips(labels) {
    var container = document.getElementById('quickChips');
    if (!container) return;
    container.innerHTML = '';
    labels.forEach(function (label) {
      var btn = document.createElement('button');
      btn.className = 'quick-chip';
      btn.type = 'button';
      btn.textContent = label;
      btn.onclick = function () {
        container.innerHTML = '';
        addMessage(label, 'user');
        processInput(label);
      };
      container.appendChild(btn);
    });
    requestAnimationFrame(updateChatFade);
  }

  /* ── Response Engine (offline fallback) ── */

  function getResponse(input) {
    var lower = input.toLowerCase().trim();
    for (var key in dialogues) {
      var category = dialogues[key];
      for (var i = 0; i < category.patterns.length; i++) {
        if (category.patterns[i].test(lower)) {
          return category.responses[Math.floor(Math.random() * category.responses.length)];
        }
      }
    }
    return fallbacks[Math.floor(Math.random() * fallbacks.length)];
  }

  function respondLocally(text) {
    var delay = 800 + Math.random() * 700;
    setTimeout(function () {
      hideTyping();
      /* A site that is not Beben must never receive Beben's dialogue set.
         When its brain is unreachable, say so plainly instead. */
      if (SPRITE_CONFIG.offline === false) {
        var offlineText = SPRITE_CONFIG.offlineText ||
          "I can't reach my brain right now, but the site itself still works. Try again in a moment.";
        setStatus('offline');
        SpriteChat.setEmotion('sad', { duration: SPRITE_CONFIG.ui.sad });
        addMessage(offlineText, 'sprite', true);
        pushHistory('assistant', offlineText.replace(/<[^>]*>/g, ''));
        if (Array.isArray(SPRITE_CONFIG.chips) && SPRITE_CONFIG.chips.length) {
          showChips(SPRITE_CONFIG.chips);
        } else {
          var offlineChips = document.getElementById('quickChips');
          if (offlineChips) offlineChips.innerHTML = '';
        }
        return;
      }
      var response = getResponse(text);
      var emotion = response.emotion || 'smiling';
      var duration = emotion === 'excited' ? SPRITE_CONFIG.ui.excited : emotion === 'sad' ? SPRITE_CONFIG.ui.sad : SPRITE_CONFIG.ui.default;
      SpriteChat.setEmotion(emotion, { duration: duration });
      addMessage(response.text, 'sprite', true);
      pushHistory('assistant', response.text.replace(/<[^>]*>/g, ''));
      if (response.chips) showChips(response.chips);
      else {
        var chips = document.getElementById('quickChips');
        if (chips) chips.innerHTML = '';
      }
      if (ttsEnabled) speak(response.text);
    }, delay);
  }

  /* ── Response Engine (live LLM via proxy) ── */

  function respondViaApi(text) {
    var payload = {
      messages: loadHistory(),
      page: currentPage(),
    };
    fetch(SPRITE_CONFIG.apiUrl, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    })
      .then(function (r) {
        if (!r.ok) throw new Error('proxy returned ' + r.status);
        return r.json();
      })
      .then(function (data) {
        var reply = (data && data.reply) ? String(data.reply).trim() : '';
        if (!reply) throw new Error('empty reply');
        hideTyping();
        setStatus('online');
        var emotion = SpriteEmotion.isEmotion(data.emotion) ? SpriteEmotion.normalize(data.emotion) : 'smiling';
        SpriteChat.setEmotion(emotion, { duration: SPRITE_CONFIG.ui.reply, force: true });
        addMessage(renderSpriteText(reply), 'sprite', true);
        pushHistory('assistant', reply);
        var chips = document.getElementById('quickChips');
        if (chips) chips.innerHTML = '';
        if (ttsEnabled) speak(reply);
      })
      .catch(function (err) {
        if (!apiWarned) {
          apiWarned = true;
          console.warn('[Sprite] Live brain unreachable, using built-in answers:', err.message);
        }
        respondLocally(text);
      });
  }

  function processInput(text) {
    cancelIntro();
    SpriteEmotion.touch();
    pushHistory('user', text);
    showTyping();
    if (SPRITE_CONFIG.apiUrl) respondViaApi(text);
    else respondLocally(text);
  }

  function autoGrow() {
    var input = document.getElementById('chatInput');
    var shell = document.getElementById('composerShell');
    if (!input || !shell) return;
    input.style.height = 'auto';
    var next = Math.min(Math.max(input.scrollHeight, 36), 160);
    input.style.height = next + 'px';
    var typing = Boolean(input.value.trim());
    shell.classList.toggle('is-typing', typing);
    requestAnimationFrame(updateChatFade);
  }

  function send() {
    var input = document.getElementById('chatInput');
    if (!input) return;
    var text = input.value.trim();
    if (!text) return;
    input.value = '';
    autoGrow();
    var chips = document.getElementById('quickChips');
    if (chips) chips.innerHTML = '';
    addMessage(text, 'user');
    processInput(text);
  }

  /* ── TTS ── */

  function speak(html) {
    var text = String(html).replace(/<[^>]*>/g, '');
    if (!('speechSynthesis' in window)) return;
    window.speechSynthesis.cancel();
    var utter = new SpeechSynthesisUtterance(text);
    utter.rate = 1.05;
    utter.pitch = 1.3;
    utter.onstart = function () { SpriteEmotion.setTalking(true); };
    utter.onend = function () { SpriteEmotion.setTalking(false); };
    utter.onerror = function () { SpriteEmotion.setTalking(false); };
    window.speechSynthesis.speak(utter);
  }

  function toggleTTS() {
    /* No button is rendered while voice output is paused. Guarding here keeps
       the public method harmless if an old page or console still calls it. */
    var btn = document.getElementById('ttsToggle');
    if (!btn) return;
    ttsEnabled = !ttsEnabled;
    btn.classList.toggle('active', ttsEnabled);
    btn.setAttribute('aria-pressed', String(ttsEnabled));
    btn.title = ttsEnabled ? 'Voice output ON' : 'Voice output OFF';
  }

  /* ── Mic ── */

  function toggleMic() {
    if (isRecording) { stopRecording(); return; }
    var SR = window.SpeechRecognition || window.webkitSpeechRecognition;
    if (!SR) return;
    recognition = new SR();
    recognition.lang = 'en-US';
    recognition.interimResults = false;
    recognition.maxAlternatives = 1;
    recognition.onresult = function (e) {
      var input = document.getElementById('chatInput');
      if (input) input.value = e.results[0][0].transcript;
      autoGrow();
      send();
      stopRecording();
    };
    recognition.onerror = function () { stopRecording(); };
    recognition.onend = function () { stopRecording(); };
    recognition.start();
    isRecording = true;
    SpriteEmotion.hold('mic');
    var mic = document.getElementById('micBtn');
    if (mic) mic.classList.add('recording');
    SpriteEmotion.setEmotion('listening', { duration: 15000, priority: 8, force: true });
  }

  function stopRecording() {
    if (recognition) {
      try { recognition.stop(); } catch (e) { /* already stopped */ }
      recognition = null;
    }
    isRecording = false;
    var mic = document.getElementById('micBtn');
    if (mic) mic.classList.remove('recording');
    SpriteEmotion.release('mic');
  }

  /* ── Navigation ── */

  function navigateTo(sectionId) {
    var el = document.getElementById(sectionId);
    if (el) {
      el.scrollIntoView({ behavior: 'smooth', block: 'start' });
      SpriteChat.setEmotion('happy', { duration: SPRITE_CONFIG.ui.navigate, force: true });
      setTimeout(function () {
        SpriteChat.setEmotion('pointing', { duration: SPRITE_CONFIG.ui.navigate, force: true });
        addMessage('Here you go! Take a look around.', 'sprite', true);
      }, 600);
      return;
    }
    window.location.href = SPRITE_CONFIG.sections[sectionId] || ('/#' + sectionId);
  }

  document.addEventListener('sprite:emotion', function (event) {
    if (!event.detail || !event.detail.emotion) return;
    SpriteChat.setEmotion(event.detail.emotion, event.detail);
  });

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init);
  } else {
    init();
  }

  return {
    open: open,
    close: close,
    send: send,
    toggleTTS: toggleTTS,
    toggleMic: toggleMic,
    navigateTo: navigateTo,
    playIntro: playIntro,
    setStatus: setStatus,
    setEmotion: function (emotion, options) { return SpriteEmotion.setEmotion(emotion, options); },
    resetEmotion: function () { return SpriteEmotion.reset(); },
    wake: function () { return SpriteEmotion.wake(); },
    sleep: function () { return SpriteEmotion.sleep(); },
    react: function (emotion, options) { return SpriteEmotion.setEmotion(emotion, options); },
    getEmotion: function () { return SpriteEmotion.getState(); },
  };
})();

/* Explicit global: inline handlers and tooling reach SpriteChat via window. */
window.SpriteChat = SpriteChat;
