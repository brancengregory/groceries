// Service worker for the groceries web UI. Keeps the app shell available
// offline and never caches API traffic (state, SSE events, QR SVGs, writes).
const CACHE_NAME = 'groceries-shell-v1';

const APP_SHELL = [
  '/',
  '/manifest.webmanifest',
  '/favicon.ico',
  '/apple-touch-icon.png',
  '/static/app.css',
  '/static/design-system/tokens.css',
  '/static/design-system/fonts/league-spartan/league-spartan-latin.woff2',
  '/static/design-system/fonts/league-spartan/league-spartan-latin-ext.woff2',
  '/static/design-system/fonts/ibm-plex-sans/ibm-plex-sans-latin.woff2',
  '/static/design-system/fonts/ibm-plex-sans/ibm-plex-sans-latin-ext.woff2',
  '/static/icons/favicon.svg',
  '/static/icons/icon-192.png',
  '/static/icons/icon-512.png',
  '/static/icons/icon-maskable-192.png',
  '/static/icons/icon-maskable-512.png',
];

const CACHEABLE_ROOT_PATHS = new Set([
  '/favicon.ico',
  '/apple-touch-icon.png',
  '/manifest.webmanifest',
]);

function isCacheableAsset(pathname) {
  return pathname.startsWith('/static/') || CACHEABLE_ROOT_PATHS.has(pathname);
}

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches
      .open(CACHE_NAME)
      .then((cache) => cache.addAll(APP_SHELL))
      .then(() => self.skipWaiting())
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) =>
        Promise.all(keys.filter((key) => key !== CACHE_NAME).map((key) => caches.delete(key)))
      )
      .then(() => self.clients.claim())
  );
});

self.addEventListener('fetch', (event) => {
  const request = event.request;
  if (request.method !== 'GET') return;

  const url = new URL(request.url);
  if (url.origin !== self.location.origin) return;
  if (url.pathname.startsWith('/api/')) return;

  if (request.mode === 'navigate') {
    event.respondWith(
      fetch(request)
        .then((response) => {
          if (response.ok) {
            const copy = response.clone();
            caches.open(CACHE_NAME).then((cache) => cache.put('/', copy));
          }
          return response;
        })
        .catch(() => caches.match('/').then((cached) => cached || Response.error()))
    );
    return;
  }

  if (isCacheableAsset(url.pathname)) {
    event.respondWith(
      caches.match(request).then((cached) => {
        if (cached) return cached;
        return fetch(request).then((response) => {
          if (response.ok) {
            const copy = response.clone();
            caches.open(CACHE_NAME).then((cache) => cache.put(request, copy));
          }
          return response;
        });
      })
    );
  }
});
