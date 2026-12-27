import { expect, test } from '@playwright/test';

test.describe('Bridge Desktop UI (mock IPC)', () => {
  test('navigates all 7 sections and verifies Wave 2 Sky, Honey & Ink workflows', async ({ page }) => {
    await page.goto('/');

    // Update banner with changelog notes in mock mode
    await expect(page.getByTestId('update-banner')).toBeVisible();
    await page.getByTestId('toggle-update-notes').click();
    await expect(page.getByTestId('update-notes')).toBeVisible();
    await page.getByTestId('dismiss-update').click();
    await expect(page.getByTestId('update-banner')).toBeHidden();

    // Devices: Cloud Map, Incoming SAS pair, Fleet Control, Comic Hint, WoL, Pairing code
    await expect(page.getByTestId('cloud-map')).toBeVisible();
    await expect(page.getByText('laptop', { exact: true })).toBeVisible();
    await expect(page.getByTestId('cursor')).toContainText('laptop');
    await expect(page.getByTestId('incoming-sas')).toHaveText('K7M2-9P4Q');
    await page.getByTestId('accept-pair').click();
    await expect(page.getByTestId('incoming-pair')).toHaveCount(0);

    // Comic speech-bubble hint
    await page.getByTestId('hint-btn-fingerprint').first().click();
    await expect(page.getByTestId('hint-bubble-fingerprint')).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('hint-bubble-fingerprint')).toBeHidden();

    // Fleet Control: Ping + WoL + Pairing code
    await page.getByTestId('ping-btn').first().click();
    await page.getByTestId('wol-btn').click();
    await page.getByTestId('show-code').click();
    await expect(page.getByTestId('pair-code')).toHaveText('483 921');

    // Layout: edit screen size on sky canvas, rotate 90°, and save
    await page.locator('[data-section="layout"]').click();
    await page.locator('svg.editor rect').first().click();
    await page.getByTestId('screen-size-editor').locator('input').first().fill('620');
    await page.getByTestId('apply-screen-size').click();
    await page.getByTestId('swap-orientation').click();
    await page.getByTestId('swap-orientation').click();
    await page.getByTestId('save-layout').click();

    // Files & Shared Clipboard History
    await page.locator('[data-section="files"]').click();
    await page.locator('button.primary').first().click();
    await expect(page.getByTestId('transfer')).toBeVisible();
    await expect(page.getByTestId('clipboard-entry')).toHaveCount(3);
    await page.getByTestId('replay-clipboard').first().click();
    await page.getByTestId('clear-clipboard').click();
    await expect(page.getByTestId('clipboard-entry')).toHaveCount(0);

    // MIDI: streams and local ports
    await page.locator('[data-section="midi"]').click();
    await expect(page.getByText('Keystation 49')).toBeVisible();
    await expect(page.getByTestId('midi-jitter')).toBeVisible();

    // Network & Doctor: pause, run Windows auto-repair, save profile
    await page.locator('[data-section="network"]').click();
    await page.locator('button').filter({ hasText: /Pause|Пауза/ }).click();
    await expect(page.getByTestId('state')).toHaveText(/paused|на паузе/);
    await page.getByTestId('repair-windows').click();
    await expect(page.getByTestId('repair-result')).toBeVisible();
    await page.locator('input[type="text"], input:not([type])').first().fill('Home');
    await page.locator('button.primary').filter({ hasText: /Save|Сохранить/ }).click();
    await expect(page.getByText('Home', { exact: true })).toBeVisible();

    // Logs: inspect & filter
    await page.locator('[data-section="logs"]').click();
    await expect(page.getByTestId('log-entry').first()).toBeVisible();

    // Settings: switch theme, activate license, switch update channel, switch language to English
    await page.locator('[data-section="settings"]').click();
    await page.getByTestId('theme-dark').click();
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
    await page.getByTestId('theme-light').click();
    await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');

    await page.getByTestId('license-key-input').fill('BRIDGE-PRO-E2E-9999');
    await page.getByTestId('activate-license-btn').click();
    await expect(page.getByTestId('license-tier')).toContainText('Pro');

    await page.getByTestId('channel-beta').click();
    await page.locator('select').selectOption('en');
    await expect(page.locator('h1')).toContainText('Settings');
    await page.getByTestId('save-settings').click();
  });
});
