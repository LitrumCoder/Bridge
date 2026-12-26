import { expect, test } from '@playwright/test';

test.describe('Bridge Desktop UI (mock IPC)', () => {
  test('navigates all 7 sections and performs core actions', async ({ page }) => {
    await page.goto('/');

    // Devices
    await expect(page.getByText('laptop', { exact: true })).toBeVisible();
    await expect(page.getByTestId('cursor')).toContainText('laptop');
    await page.getByTestId('show-code').click();
    await expect(page.getByTestId('pair-code')).toHaveText('483 921');

    // Layout: edit screen size and save
    await page.locator('[data-section="layout"]').click();
    await page.locator('svg.editor rect').first().click();
    await page.getByTestId('screen-size-editor').locator('input').first().fill('620');
    await page.getByTestId('screen-size-editor').locator('button').click();
    await page.getByTestId('save-layout').click();

    // Files: send mocked file
    await page.locator('[data-section="files"]').click();
    await page.locator('button.primary').first().click();
    await expect(page.getByTestId('transfer')).toBeVisible();

    // MIDI: streams and local ports
    await page.locator('[data-section="midi"]').click();
    await expect(page.getByText('Keystation 49')).toBeVisible();
    await expect(page.getByTestId('midi-jitter')).toBeVisible();

    // Network: pause & save profile
    await page.locator('[data-section="network"]').click();
    await page.locator('button').filter({ hasText: /Pause|Пауза/ }).click();
    await expect(page.getByTestId('state')).toHaveText(/paused|на паузе/);
    await page.locator('input[type="text"], input:not([type])').first().fill('Home');
    await page.locator('button.primary').filter({ hasText: /Save|Сохранить/ }).click();
    await expect(page.getByText('Home', { exact: true })).toBeVisible();

    // Logs: filter
    await page.locator('[data-section="logs"]').click();
    await expect(page.getByTestId('log-entry')).toHaveCount(2);

    // Settings: switch language to English and verify
    await page.locator('[data-section="settings"]').click();
    await page.locator('select').selectOption('en');
    await expect(page.locator('h1')).toHaveText('Settings');
    await page.getByTestId('save-settings').click();
  });
});
