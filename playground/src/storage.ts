// localStorage that never throws. Reading `window.localStorage` throws when the browser blocks
// storage (cookies blocked, some private modes, sandboxed iframes), and `setItem` throws when the
// quota is full. The playground only uses storage to keep edits and progress, so it keeps working
// without it: reads find nothing and writes are dropped.

function storage(): Storage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

export function readItem(key: string): string | null {
  try {
    return storage()?.getItem(key) ?? null;
  } catch {
    return null;
  }
}

export function writeItem(key: string, value: string): void {
  try {
    storage()?.setItem(key, value);
  } catch {
    // Quota exceeded or storage blocked: the value is simply not kept.
  }
}

export function removeItem(key: string): void {
  try {
    storage()?.removeItem(key);
  } catch {
    // Storage blocked: there is nothing to remove.
  }
}

/** Every key in storage; empty when storage is not available. */
export function storageKeys(): string[] {
  const keys: string[] = [];
  try {
    const store = storage();
    if (!store) {
      return keys;
    }
    for (let i = 0; i < store.length; i++) {
      const key = store.key(i);
      if (key !== null) {
        keys.push(key);
      }
    }
  } catch {
    // Storage blocked: no keys.
  }
  return keys;
}
