import { test, expect } from '@playwright/test';

test.describe('Settings', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
    await page.waitForLoadState('networkidle');
    await page.click('text=Settings');
  });

  test('model profile selector works', async ({ page }) => {
    const select = page.locator('select').first();
    await expect(select).toHaveValue('standard');
    await select.selectOption('lite');
    await expect(select).toHaveValue('lite');
    await select.selectOption('pro');
    await expect(select).toHaveValue('pro');
  });

  test('OCR checkbox toggles', async ({ page }) => {
    const checkbox = page.locator('#ocr');
    await expect(checkbox).not.toBeChecked();
    await checkbox.check();
    await expect(checkbox).toBeChecked();
    await checkbox.uncheck();
    await expect(checkbox).not.toBeChecked();
  });

  test('LLM endpoint input accepts value', async ({ page }) => {
    const input = page.locator('input[placeholder="http://localhost:11434"]');
    await input.fill('http://localhost:11434');
    await expect(input).toHaveValue('http://localhost:11434');
  });

  test('excluded folders textarea accepts patterns', async ({ page }) => {
    const textarea = page.locator('textarea');
    await textarea.fill('node_modules\n.git\ntarget\ndist');
    await expect(textarea).toHaveValue('node_modules\n.git\ntarget\ndist');
  });

  test('Save Settings button exists', async ({ page }) => {
    await expect(page.locator('button:has-text("Save Settings")')).toBeVisible();
  });

  test('ML Initialize button visible when not initialized', async ({ page }) => {
    await expect(page.locator('button:has-text("Initialize ML Pipeline")')).toBeVisible();
  });
});