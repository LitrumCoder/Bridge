<script lang="ts">
  export type IconName =
    | 'bee'
    | 'spark'
    | 'windows'
    | 'macos'
    | 'linux'
    | 'android'
    | 'device'
    | 'network'
    | 'cloud'
    | 'wifi'
    | 'battery'
    | 'battery-charging'
    | 'lock'
    | 'sleep'
    | 'display-off'
    | 'volume'
    | 'volume-mute'
    | 'play'
    | 'pause'
    | 'next'
    | 'prev'
    | 'midi'
    | 'files'
    | 'folder'
    | 'clipboard'
    | 'copy'
    | 'replay'
    | 'trash'
    | 'license'
    | 'crown'
    | 'doctor'
    | 'shield'
    | 'wrench'
    | 'update'
    | 'download'
    | 'check'
    | 'x'
    | 'alert'
    | 'info'
    | 'settings'
    | 'logs'
    | 'layout'
    | 'cursor'
    | 'link'
    | 'ping'
    | 'wol'
    | 'qr'
    | 'sun'
    | 'moon'
    | 'chevron-down'
    | 'chevron-right'
    | 'help'
    | 'wizard'
    | 'refresh';

  interface Props {
    name: IconName;
    size?: number;
    class?: string;
  }

  let { name, size = 18, class: className = '' }: Props = $props();
</script>

{#if name === 'bee'}
  <!-- Original handcrafted Bridge bumblebee mascot: honey body, ink stripes, warm translucent wing -->
  <svg
    width={size}
    height={size}
    viewBox="0 0 28 28"
    fill="none"
    class={className}
    aria-hidden="true"
  >
    <path
      d="M11.5 11C9.5 6.5 13 3.5 16.5 5.2C18.5 6.2 18.2 9.4 15.6 11.4"
      fill="#FCE5B8"
      stroke="#16120F"
      stroke-width="1.65"
      stroke-linecap="round"
      stroke-linejoin="round"
    />
    <path
      d="M14.5 11.2C15.5 7.4 19.8 6.4 21.8 8.7C23.1 10.2 21.6 12.6 18.5 13"
      fill="#FFFDF5"
      stroke="#16120F"
      stroke-width="1.65"
      stroke-linecap="round"
      stroke-linejoin="round"
    />
    <ellipse cx="14" cy="16.2" rx="7.6" ry="5.5" fill="#F7C927" stroke="#16120F" stroke-width="1.75" />
    <path d="M11.3 11.1C10.5 14 10.5 18.4 11.3 21.3" stroke="#16120F" stroke-width="2.1" stroke-linecap="round" />
    <path d="M15.6 10.9C14.8 14 14.8 18.4 15.6 21.5" stroke="#16120F" stroke-width="2.1" stroke-linecap="round" />
    <circle cx="8.8" cy="15.3" r="1.15" fill="#16120F" />
    <path d="M8.5 12.2L6.3 9.7M10.4 11.4L9.2 8.7" stroke="#16120F" stroke-width="1.5" stroke-linecap="round" />
    <path d="M21.6 16.2L24.2 16.2" stroke="#16120F" stroke-width="1.75" stroke-linecap="round" />
  </svg>
{:else}
  <svg
    width={size}
    height={size}
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.75"
    stroke-linecap="round"
    stroke-linejoin="round"
    class={className}
    aria-hidden="true"
  >
    {#if name === 'spark'}
      <path d="M13 2L4.5 13.5H12L11 22L19.5 10.5H12L13 2Z" />
    {:else if name === 'windows'}
      <rect x="3" y="4" width="8" height="7" rx="1" />
      <rect x="13" y="4" width="8" height="7" rx="1" />
      <rect x="3" y="13" width="8" height="7" rx="1" />
      <rect x="13" y="13" width="8" height="7" rx="1" />
    {:else if name === 'macos'}
      <rect x="3" y="4" width="18" height="12" rx="2.5" />
      <path d="M2 19.5H22" />
      <circle cx="12" cy="10" r="1.6" />
    {:else if name === 'linux'}
      <path d="M12 3C9.2 3 7.5 5.4 7.5 8.5C7.5 10.6 6.2 12.8 6.2 15.2C6.2 18.2 8.4 20 12 20C15.6 20 17.8 18.2 17.8 15.2C17.8 12.8 16.5 10.6 16.5 8.5C16.5 5.4 14.8 3 12 3Z" />
      <path d="M10.2 8.2H10.3M13.8 8.2H13.9" />
      <path d="M10.5 10.6L12 11.7L13.5 10.6" />
      <path d="M8.5 20.5L7 21.5M15.5 20.5L17 21.5" />
    {:else if name === 'android'}
      <rect x="7" y="3" width="10" height="18" rx="2.2" />
      <path d="M10.5 6H13.5" />
      <circle cx="12" cy="17.5" r="0.8" fill="currentColor" />
    {:else if name === 'device'}
      <rect x="3" y="4" width="18" height="13" rx="2" />
      <path d="M8 20H16M12 17V20" />
    {:else if name === 'network'}
      <circle cx="12" cy="5" r="2.5" />
      <circle cx="5.5" cy="18" r="2.5" />
      <circle cx="18.5" cy="18" r="2.5" />
      <path d="M10.6 7.1L6.9 15.8M13.4 7.1L17.1 15.8M8 18H16" />
    {:else if name === 'cloud'}
      <path d="M7 18.5H17.5C19.7 18.5 21.5 16.8 21.5 14.6C21.5 12.6 20 11 18 10.8C17.4 7.8 14.8 5.5 11.6 5.5C8.5 5.5 5.9 7.8 5.4 10.8C3.7 11.2 2.5 12.7 2.5 14.5C2.5 16.7 4.5 18.5 7 18.5Z" />
    {:else if name === 'wifi'}
      <path d="M4 9.5C8.6 5.6 15.4 5.6 20 9.5" />
      <path d="M7.2 13C10 10.7 14 10.7 16.8 13" />
      <path d="M10.4 16.3C11.4 15.5 12.6 15.5 13.6 16.3" />
      <circle cx="12" cy="19.2" r="0.9" fill="currentColor" />
    {:else if name === 'battery'}
      <rect x="2.5" y="7" width="16.5" height="10" rx="2" />
      <path d="M21 10V14" />
      <path d="M6 10.5V13.5M9.5 10.5V13.5" />
    {:else if name === 'battery-charging'}
      <rect x="2.5" y="7" width="16.5" height="10" rx="2" />
      <path d="M21 10V14" />
      <path d="M11.5 9L9.2 12.2H12.2L10 15" />
    {:else if name === 'lock'}
      <rect x="5" y="11" width="14" height="10" rx="2" />
      <path d="M8 11V7.5C8 5.3 9.8 3.5 12 3.5C14.2 3.5 16 5.3 16 7.5V11" />
    {:else if name === 'sleep'}
      <path d="M19.5 14.8A7.8 7.8 0 0 1 9.2 4.5A7.8 7.8 0 1 0 19.5 14.8Z" />
    {:else if name === 'display-off'}
      <rect x="3" y="4" width="18" height="12" rx="2" />
      <path d="M8 20H16M12 16V20M4 20L20 4" />
    {:else if name === 'volume'}
      <path d="M4 9.5H8L13 5V19L8 14.5H4Z" />
      <path d="M16.5 8.5C18.2 10.2 18.2 13.8 16.5 15.5" />
      <path d="M19.2 6.2C22 9.4 22 14.6 19.2 17.8" />
    {:else if name === 'volume-mute'}
      <path d="M4 9.5H8L13 5V19L8 14.5H4Z" />
      <path d="M17 9.5L21 14.5M21 9.5L17 14.5" />
    {:else if name === 'play'}
      <polygon points="7,5 19,12 7,19" />
    {:else if name === 'pause'}
      <rect x="6" y="5" width="4" height="14" rx="1" />
      <rect x="14" y="5" width="4" height="14" rx="1" />
    {:else if name === 'next'}
      <polygon points="5,6 14,12 5,18" />
      <path d="M18 6V18" />
    {:else if name === 'prev'}
      <polygon points="19,6 10,12 19,18" />
      <path d="M6 6V18" />
    {:else if name === 'midi'}
      <rect x="3" y="5" width="18" height="14" rx="2" />
      <path d="M7.5 5V13M12 5V13M16.5 5V13M9.5 13V19M14.5 13V19" />
    {:else if name === 'files'}
      <path d="M6 3H14L19 8V20C19 20.6 18.6 21 18 21H6C5.4 21 5 20.6 5 20V4C5 3.4 5.4 3 6 3Z" />
      <path d="M14 3V8H19" />
    {:else if name === 'folder'}
      <path d="M3 7C3 5.9 3.9 5 5 5H9.5L11.5 7.5H19C20.1 7.5 21 8.4 21 9.5V18C21 19.1 20.1 20 19 20H5C3.9 20 3 19.1 3 18V7Z" />
    {:else if name === 'clipboard'}
      <rect x="5" y="5" width="14" height="16" rx="2" />
      <path d="M9 3.5H15V6.5H9Z" />
      <path d="M8.5 11H15.5M8.5 15H13.5" />
    {:else if name === 'copy'}
      <rect x="9" y="9" width="11" height="11" rx="2" />
      <path d="M5 15H4C3.4 15 3 14.6 3 14V4C3 3.4 3.4 3 4 3H14C14.6 3 15 3.4 15 4V5" />
    {:else if name === 'replay'}
      <path d="M4 12A8 8 0 1 1 6.4 17.6" />
      <path d="M4 17V12H9" />
    {:else if name === 'trash'}
      <path d="M4 7H20M9.5 4H14.5M6.5 7L7.5 20H16.5L17.5 7" />
      <path d="M10 11V16M14 11V16" />
    {:else if name === 'license'}
      <rect x="3" y="5" width="18" height="14" rx="2.5" />
      <circle cx="9" cy="12" r="2.2" />
      <path d="M14 10H18M14 14H17" />
    {:else if name === 'crown'}
      <path d="M3.5 17.5L5 7.5L9.5 11.5L12 6L14.5 11.5L19 7.5L20.5 17.5H3.5Z" />
      <path d="M4 20H20" />
    {:else if name === 'doctor'}
      <path d="M6 4V10A5 5 0 0 0 16 10V4" />
      <path d="M11 15V17A3.5 3.5 0 0 0 18 17V14" />
      <circle cx="18" cy="12" r="2" />
    {:else if name === 'shield'}
      <path d="M12 3L19 6V11.5C19 16 16 19.5 12 21C8 19.5 5 16 5 11.5V6L12 3Z" />
      <path d="M9.2 12.2L11.2 14.2L15.2 10" />
    {:else if name === 'wrench'}
      <path d="M14.7 6.3A4.5 4.5 0 0 0 20 11.6L11.5 20.1A2 2 0 1 1 8.7 17.3L17.2 8.8A4.5 4.5 0 0 0 14.7 6.3Z" />
    {:else if name === 'update'}
      <path d="M12 3V14M8 10L12 14L16 10" />
      <path d="M4 17V19C4 20.1 4.9 21 6 21H18C19.1 21 20 20.1 20 19V17" />
    {:else if name === 'download'}
      <path d="M12 4V15M7.5 10.5L12 15L16.5 10.5M4 19.5H20" />
    {:else if name === 'check'}
      <path d="M5 12.5L9.5 17L19 7.5" />
    {:else if name === 'x'}
      <path d="M6 6L18 18M18 6L6 18" />
    {:else if name === 'alert'}
      <path d="M12 3.5L21 19.5H3L12 3.5Z" />
      <path d="M12 10V14" />
      <circle cx="12" cy="17" r="0.8" fill="currentColor" />
    {:else if name === 'info'}
      <circle cx="12" cy="12" r="9" />
      <path d="M12 11V16" />
      <circle cx="12" cy="8" r="0.8" fill="currentColor" />
    {:else if name === 'settings'}
      <circle cx="12" cy="12" r="3" />
      <path d="M12 3V5.5M12 18.5V21M3 12H5.5M18.5 12H21M5.6 5.6L7.4 7.4M16.6 16.6L18.4 18.4M18.4 5.6L16.6 7.4M7.4 16.6L5.6 18.4" />
    {:else if name === 'logs'}
      <path d="M4 6H20M4 12H16M4 18H12" />
      <circle cx="18.5" cy="16.5" r="2.5" />
    {:else if name === 'layout'}
      <rect x="3" y="5" width="9" height="10" rx="1.5" />
      <rect x="14" y="8" width="7" height="10" rx="1.5" />
    {:else if name === 'cursor'}
      <path d="M5.5 4L18.5 11.2L12.6 12.9L10.3 19L5.5 4Z" />
    {:else if name === 'link'}
      <path d="M10 13.5A4 4 0 0 0 15.6 13.5L18.4 10.7A4 4 0 0 0 12.8 5.1L11.2 6.7" />
      <path d="M14 10.5A4 4 0 0 0 8.4 10.5L5.6 13.3A4 4 0 0 0 11.2 18.9L12.8 17.3" />
    {:else if name === 'ping'}
      <circle cx="12" cy="12" r="2.5" />
      <path d="M7.5 16.5A6.5 6.5 0 0 1 7.5 7.5M16.5 7.5A6.5 6.5 0 0 1 16.5 16.5" />
      <path d="M4.5 19.5A10.5 10.5 0 0 1 4.5 4.5M19.5 4.5A10.5 10.5 0 0 1 19.5 19.5" />
    {:else if name === 'wol'}
      <path d="M12 3V11" />
      <path d="M6.8 6.8A7.5 7.5 0 1 0 17.2 6.8" />
    {:else if name === 'qr'}
      <rect x="3.5" y="3.5" width="6.5" height="6.5" rx="1" />
      <rect x="14" y="3.5" width="6.5" height="6.5" rx="1" />
      <rect x="3.5" y="14" width="6.5" height="6.5" rx="1" />
      <path d="M14 14H17V17H14Z M19 14H20.5V20.5H14V19" />
    {:else if name === 'sun'}
      <circle cx="12" cy="12" r="4" />
      <path d="M12 2.5V5M12 19V21.5M2.5 12H5M19 12H21.5M5.3 5.3L7.1 7.1M16.9 16.9L18.7 18.7M18.7 5.3L16.9 7.1M7.1 16.9L5.3 18.7" />
    {:else if name === 'moon'}
      <path d="M19.2 14.5A7.4 7.4 0 0 1 9.5 4.8A7.4 7.4 0 1 0 19.2 14.5Z" />
    {:else if name === 'chevron-down'}
      <path d="M6 9L12 15L18 9" />
    {:else if name === 'chevron-right'}
      <path d="M9 6L15 12L9 18" />
    {:else if name === 'help'}
      <circle cx="12" cy="12" r="9" />
      <path d="M9.5 9.2A2.6 2.6 0 0 1 14.5 10C14.5 11.7 12 12.1 12 13.8" />
      <circle cx="12" cy="17" r="0.8" fill="currentColor" />
    {:else if name === 'wizard'}
      <path d="M4 20L15 9M12 6L18 12" />
      <path d="M18 4V7M16.5 5.5H19.5M8 4V6M7 5H9M19 15V17M18 16H20" />
    {:else if name === 'refresh'}
      <path d="M20 12A8 8 0 1 1 17.5 6.2" />
      <path d="M20 4V9.5H14.5" />
    {/if}
  </svg>
{/if}
