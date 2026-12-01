import { test, expect } from '@playwright/test';

test.describe('Other Views', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
    await page.waitForLoadState('networkidle');
  });

  test('Storage Analyzer view loads', async ({ page }) => {
    await page.click('text=Storage Analyzer');
    await expect(page.locator('text=Storage Analyzer')).toBeVisible();
    await expect(page.locator('text=Total Size')).toBeVisible();
    await expect(page.locator('text=Files')).toBeVisible();
    await expect(page.locator('text=Folders')).toBeVisible();
    await expect(page.locator('text=Reclaimable')).toBeVisible();
    await expect(page.locator('button:has-text("Refresh")')).toBeVisible();
  });

  test('Duplicate Center view loads', async ({ page }) => {
    await page.click('text=Duplicate Center');
    await expect(page.locator('text=Duplicate Center')).toBeVisible();
    await expect(page.locator('button:has-text("Refresh")')).toBeVisible();
  });

  test('Smart Folders (Clusters) view loads', async ({ page }) => {
    await page.click('text=Smart Folders');
    await expect(page.locator('text=Smart Folders (Clusters)')).toBeVisible();
    await expect(page.locator('button:has-text("Refresh")')).toBeVisible();
  });

  test('Action History view loads', async ({ page }) => {
    await page.click('text=Action History');
    await expect(page.locator('text=Action History')).toBeVisible();
    await expect(page.locator('button:has-text("Refresh")')).toBeVisible();
  });

  test('Smart Import view shows coming soon', async ({ page }) => {
    await page.click('text=Smart Import');
    await expect(page.locator('text=Smart Import')).toBeVisible();
    await expect(page.locator('text=Coming soon')).toBeVisible();
  });
});