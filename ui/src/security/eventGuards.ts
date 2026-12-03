/**
 * Shape guards for everything that arrives from Rust (or from the mock
 * BroadcastChannel). The IPC client drops any event whose payload does not
 * match the generated contract, so handlers never see malformed data.
 */
import type { IncomingMessage, IpcEventMap, IpcEventName } from '../types/contracts';
import { isPlainObject } from './objects';

const MAX_ID = 128;
const MAX_TEXT = 4096;
const MAX_URL = 8192;

function isId(v: unknown): v is string {
  return typeof v === 'string' && v.length > 0 && v.length <= MAX_ID;
}
function isText(v: unknown, max = MAX_TEXT): v is string {
  return typeof v === 'string' && v.length <= max;
}
function isBool(v: unknown): v is boolean {
  return typeof v === 'boolean';
}
function isFiniteNumber(v: unknown): v is number {
  return typeof v === 'number' && Number.isFinite(v);
}
function optional(v: unknown, check: (x: unknown) => boolean): boolean {
  return v === undefined || check(v);
}

const LOAD_STATES = new Set(['loading', 'complete']);
const SECURITY_STATES = new Set(['secure', 'insecure', 'error']);
const CONTEXT_KINDS = new Set(['page', 'link', 'image', 'selection', 'audio', 'video']);
const BLOCKED_REASONS = new Set(['scheme', 'popup', 'externalScheme']);
const DOWNLOAD_STATES = new Set(['inProgress', 'completed', 'interrupted']);
const IMPORT_STAGES = new Set(['bookmarks', 'history', 'done']);

function isCount(v: unknown): v is number {
  return isFiniteNumber(v) && Number.isInteger(v) && v >= 0;
}

type Guard = (p: Record<string, unknown>) => boolean;

const GUARDS: { [K in IpcEventName]: Guard } = {
  'tile.title': (p) => isId(p.id) && isText(p.title),
  'tile.favicon': (p) => isId(p.id) && isText(p.url, 2 * 1024 * 1024),
  'tile.url': (p) => isId(p.id) && isText(p.url, MAX_URL),
  'tile.loadState': (p) =>
    isId(p.id) &&
    typeof p.state === 'string' &&
    LOAD_STATES.has(p.state) &&
    optional(p.progress, (x) => isFiniteNumber(x) && x >= 0 && x <= 1),
  'tile.audio': (p) => isId(p.id) && isBool(p.playing) && isBool(p.muted),
  'tile.security': (p) => isId(p.id) && typeof p.state === 'string' && SECURITY_STATES.has(p.state),
  'tile.navState': (p) => isId(p.id) && isBool(p.canBack) && isBool(p.canForward),
  'tile.newWindow': (p) =>
    isId(p.openerId) &&
    isText(p.url, MAX_URL) &&
    optional(p.profileId, (x) => x === null || isId(x)) &&
    optional(p.private, isBool),
  'tile.navigationBlocked': (p) =>
    isId(p.id) && isText(p.url, MAX_URL) && typeof p.reason === 'string' && BLOCKED_REASONS.has(p.reason),
  'tile.contextMenu': (p) =>
    isId(p.id) &&
    isFiniteNumber(p.x) &&
    isFiniteNumber(p.y) &&
    typeof p.kind === 'string' &&
    CONTEXT_KINDS.has(p.kind) &&
    optional(p.linkUrl, (x) => isText(x, MAX_URL)) &&
    optional(p.srcUrl, (x) => isText(x, MAX_URL)) &&
    optional(p.selection, (x) => isText(x)),
  'tile.permission': (p) =>
    isId(p.id) &&
    isFiniteNumber(p.requestId) &&
    Number.isInteger(p.requestId) &&
    p.requestId >= 0 &&
    isText(p.kind, 64) &&
    isText(p.origin, 2048),
  'tile.fullscreen': (p) => isId(p.id) && isBool(p.on),
  'tile.crashed': (p) => isId(p.id) && isText(p.reason, 256),
  'tile.focusChanged': (p) => p.id === null || isId(p.id),
  'download.progress': (p) =>
    isId(p.id) &&
    isText(p.url, MAX_URL) &&
    isText(p.file, 1024) &&
    isFiniteNumber(p.received) &&
    p.received >= 0 &&
    (p.total === null || (isFiniteNumber(p.total) && p.total >= 0)) &&
    typeof p.state === 'string' &&
    DOWNLOAD_STATES.has(p.state) &&
    optional(p.tileId, isId),
  'shell.keys': (p) => isText(p.combo, 32),
  'store.broadcast': (p) => isText(p.channel, 64) && 'payload' in p,
  'tile.blockedCount': (p) => isId(p.id) && isFiniteNumber(p.count) && Number.isInteger(p.count) && p.count >= 0,
  'widget.message': (p) => isId(p.cardId) && isPlainObject(p.message),
  'widget.permission': (p) =>
    isId(p.cardId) &&
    isFiniteNumber(p.requestId) &&
    Number.isInteger(p.requestId) &&
    p.requestId >= 0 &&
    isText(p.widgetId, MAX_ID) &&
    isText(p.widgetName, 128) &&
    isText(p.permission, 300),
  'widget.toast': (p) => isId(p.cardId) && isText(p.widgetId, MAX_ID) && isText(p.message, 400) && isText(p.kind, 16),
  'widget.openUrl': (p) => isId(p.cardId) && isText(p.widgetId, MAX_ID) && isText(p.url, MAX_URL),
  'widgets.changed': (p) =>
    isPlainObject(p.state) && isBool(p.state.developerMode) && Array.isArray(p.state.packages),
  'shell.launch': (p) =>
    p.kind === 'newCard' || p.kind === 'privateSpace' || (p.kind === 'openUrl' && isText(p.url, MAX_URL)),
  'import.progress': (p) =>
    typeof p.stage === 'string' && IMPORT_STAGES.has(p.stage) && isCount(p.done) && (p.total === null || isCount(p.total)),
  'session.restored': (p) =>
    (p.profileId === null || isText(p.profileId, MAX_ID)) &&
    (p.activeSpaceId === null || isText(p.activeSpaceId, MAX_ID)) &&
    Array.isArray(p.tiles),
};

export function isKnownEventName(name: unknown): name is IpcEventName {
  return typeof name === 'string' && Object.prototype.hasOwnProperty.call(GUARDS, name);
}

export function isValidEventPayload<E extends IpcEventName>(
  name: E,
  payload: unknown,
): payload is IpcEventMap[E] {
  if (!isPlainObject(payload)) return false;
  try {
    return GUARDS[name](payload);
  } catch {
    return false;
  }
}

/** Validates the envelope of a Rust → UI message. */
export function isValidIncomingMessage(data: unknown): data is IncomingMessage {
  if (!isPlainObject(data)) return false;
  if (data.kind === 'result') {
    if (!isFiniteNumber(data.id) || !isBool(data.ok)) return false;
    if (data.ok === false) {
      const err = data.error;
      return isPlainObject(err) && typeof err.code === 'string' && typeof err.message === 'string';
    }
    return true;
  }
  if (data.kind === 'event') {
    return isKnownEventName(data.name) && isValidEventPayload(data.name, data.payload);
  }
  return false;
}
