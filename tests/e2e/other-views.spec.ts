import { test, expect } from '@playwright/test';

test.describe('Other Views', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
    await page.waitForLoadState('networkidle');
  });

  test('Storage Analyzer view loads', async ({ page }) => {
    await page.click('text=Storage Analyzer');
    await expect(page.locator('text=Storage Analyzer').first()).toBeVisible();
    await expect(page.locator('text=Total Size').first()).toBeVisible();
    await expect(page.locator('text=Files').first()).toBeVisible();
    await expect(page.locator('text=Folders').first()).toBeVisible();
    await expect(page.locator('text=Reclaimable').first()).toBeVisible();
    await expect(page.locator('button:has-text("Refresh")')).toBeVisible();
  });

  test('Duplicate Center view loads', async ({ page }) => {
    await page.click('text=Duplicate Center');
    await expect(page.locator('text=Duplicate Center').first()).toBeVisible();
    await expect(page.locator('button:has-text("Refresh")')).toBeVisible();
  });

  test('Smart Folders (Clusters) view loads', async ({ page }) => {
    await page.click('text=Smart Folders');
    await expect(page.locator('text=Smart Folders (Clusters)').first()).toBeVisible();
    await expect(page.locator('button:has-text("Refresh")')).toBeVisible();
  });

  test('Action History view loads', async ({ page }) => {
    await page.click('text=Action History');
    await expect(page.locator('text=Action History').first()).toBeVisible();
    await expect(page.locator('button:has-text("Refresh")')).toBeVisible();
  });

  test('Smart Import view loads', async ({ page }) => {
    await page.click('text=Smart Import');
    await expect(page.locator('text=Smart Import').first()).toBeVisible();
    await expect(page.locator('text=Smart Import Dropzone').first()).toBeVisible();
  });
});