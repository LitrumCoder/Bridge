<script lang="ts">
  interface Props {
    variant?: 'cloud' | 'empty-cloud';
    width?: number;
    class?: string;
  }

  let { variant = 'cloud', width = 128, class: className = '' }: Props = $props();
</script>

{#if variant === 'empty-cloud'}
  <!-- Original sunlit cumulus cloud + little honey bee for empty states -->
  <svg
    width={width}
    height={Math.round(width * 0.56)}
    viewBox="0 0 180 100"
    fill="none"
    class={`sky-art ${className}`}
    aria-hidden="true"
  >
    <path
      d="M34 78H146C159 78 168 69 168 58C168 48 160 40 149 39C145 23 130 13 113 13C99 13 87 21 81 32C76 28 70 26 63 26C48 26 36 37 35 51C25 53 18 60 18 68C18 74 25 78 34 78Z"
      fill="var(--cloud-rim)"
      opacity="0.55"
      transform="translate(3 4)"
    />
    <path
      class="empty-cloud-body"
      d="M34 78H146C159 78 168 69 168 58C168 48 160 40 149 39C145 23 130 13 113 13C99 13 87 21 81 32C76 28 70 26 63 26C48 26 36 37 35 51C25 53 18 60 18 68C18 74 25 78 34 78Z"
      fill="var(--panel)"
      stroke="var(--line)"
      stroke-width="2"
      stroke-linejoin="round"
    />
    <path
      d="M36 73H144C152 73 160 67 161 59C152 64 139 67 118 67C89 67 60 62 36 73Z"
      fill="var(--cloud-warm)"
    />
    <!-- Dashed bee trail -->
    <path
      class="bee-trail"
      d="M26 34C38 22 58 22 72 30"
      stroke="var(--line)"
      stroke-width="1.6"
      stroke-dasharray="4 4"
      stroke-linecap="round"
    />
    <!-- Mini handcrafted bee -->
    <g transform="translate(76 19)">
      <path d="M9 9C7 4 11 1.5 14 3.5C15.5 4.5 15 7.5 13 9" fill="#FCE5B8" stroke="#16120F" stroke-width="1.5" />
      <ellipse cx="11" cy="13" rx="6.5" ry="4.5" fill="#F7C927" stroke="#16120F" stroke-width="1.6" />
      <path d="M9 8.8V17.2M12.8 8.8V17.2" stroke="#16120F" stroke-width="1.8" />
      <circle cx="6.8" cy="12.4" r="0.9" fill="#16120F" />
    </g>
  </svg>
{:else}
  <!-- Original warm-tinted sunlit cumulus puff -->
  <svg
    width={width}
    height={Math.round(width * 0.52)}
    viewBox="0 0 140 72"
    fill="none"
    class={`sky-art ${className}`}
    aria-hidden="true"
  >
    <path
      class="puff-body"
      d="M24 60H116C126 60 134 53 134 44C134 36 127 29 118 28C115 16 103 8 89 8C77 8 67 14 62 23C58 20 53 19 47 19C35 19 26 28 25 39C16 40 10 46 10 52C10 57 16 60 24 60Z"
      fill="var(--panel)"
    />
    <path
      d="M22 57H118C124 57 130 52 131 46C123 50 112 52 94 52C68 52 44 48 22 57Z"
      fill="var(--cloud-warm)"
    />
    <path
      d="M32 60H114C121 60 128 56 131 51"
      stroke="var(--cloud-rim)"
      stroke-width="2.2"
      stroke-linecap="round"
    />
  </svg>
{/if}

<style>
  :global(:root[data-theme='dark']) .empty-cloud-body {
    fill: #24334b;
    stroke: #607ca3;
  }

  :global(:root[data-theme='dark']) .bee-trail {
    stroke: #e8a87c;
  }

  :global(:root[data-theme='dark']) .puff-body {
    fill: #233249;
  }

  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme='light'])) .empty-cloud-body {
      fill: #24334b;
      stroke: #607ca3;
    }

    :global(:root:not([data-theme='light'])) .bee-trail {
      stroke: #e8a87c;
    }

    :global(:root:not([data-theme='light'])) .puff-body {
      fill: #233249;
    }
  }
</style>
