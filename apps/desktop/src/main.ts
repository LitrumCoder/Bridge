import './app.css';

import { mount } from 'svelte';

import App from './App.svelte';
import Overlay from './Overlay.svelte';
import { applyTheme, settings } from './lib/settings.svelte';

const isOverlay = new URLSearchParams(window.location.search).get('overlay') === '1';

if (import.meta.env.MODE === 'mock' && !isOverlay) {
  const { install } = await import('./lib/mock');
  install();
}

applyTheme(settings.theme);
document.documentElement.lang = settings.lang;

const root = isOverlay ? Overlay : App;
export default mount(root, { target: document.getElementById('app')! });
