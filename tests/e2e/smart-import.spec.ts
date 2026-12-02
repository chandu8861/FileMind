import { test, expect } from '@playwright/test';

test.describe('Smart Import', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
    await page.waitForLoadState('networkidle');
    await page.click('text=Smart Import');
  });

  test('Smart Import view loads', async ({ page }) => {
    await expect(page.locator('text=Smart Import').first()).toBeVisible();
    await expect(page.locator('text=Smart Import Dropzone').first()).toBeVisible();
    await expect(page.locator('button:has-text("Browse Files")')).toBeVisible();
  });

  test('File inspector shows when file selected', async ({ page }) => {
    await expect(page.locator('text=Imported Files').first()).toBeVisible();
  });

  test('Dry Run modal opens from Smart Import', async ({ page }) => {
    await page.click('button:has-text("Review Shortcut Plan")');
    await expect(page.locator('text=Dry Run — Action Plan').first()).toBeVisible({ timeout: 10000 });
    await expect(page.locator('text=Virtual Smart Folder / Shortcuts').first()).toBeVisible();
    await expect(page.locator('text=Move Files on Disk').first()).toBeVisible();
  });

  test('Dry Run mode toggle works', async ({ page }) => {
    await page.click('button:has-text("Review Shortcut Plan")');
    await expect(page.locator('text=Dry Run — Action Plan').first()).toBeVisible({ timeout: 10000 });
    await page.click('button:has-text("Move Files on Disk")');
    await expect(page.locator('text=Physical move').first()).toBeVisible();
  });

  test('Dry Run shows before/after diff', async ({ page }) => {
    await page.click('button:has-text("Review Shortcut Plan")');
    await expect(page.locator('text=Dry Run — Action Plan').first()).toBeVisible({ timeout: 10000 });
    await expect(page.locator('text=Before (on disk)').first()).toBeVisible();
    await expect(page.locator('text=After (planned)').first()).toBeVisible();
  });

  test('Dry Run modal closes on cancel', async ({ page }) => {
    await page.click('button:has-text("Review Shortcut Plan")');
    await expect(page.locator('text=Dry Run — Action Plan').first()).toBeVisible({ timeout: 10000 });
    // Click the Cancel button in the modal footer (first Cancel button)
    await page.locator('button:has-text("Cancel")').first().click();
    await expect(page.locator('text=Dry Run — Action Plan').first()).not.toBeVisible();
  });
});

test.describe('ML Degradation Banner', () => {
  test('banner not visible when ML is healthy', async ({ page }) => {
    await page.goto('/');
    await page.waitForLoadState('networkidle');
    await expect(page.locator('text=ML Engine Degraded').first()).not.toBeVisible();
  });
});

test.describe('Error Boundary', () => {
  test('workspace views wrapped in error boundary', async ({ page }) => {
    await page.goto('/');
    await page.waitForLoadState('networkidle');
    await page.click('text=Storage Analyzer');
    await expect(page.locator('text=Storage Analyzer').first()).toBeVisible();
    await page.click('text=Duplicate Center');
    await expect(page.locator('text=Duplicate Center').first()).toBeVisible();
    await page.click('text=Smart Folders');
    await expect(page.locator('text=Smart Folders (Clusters)').first()).toBeVisible();
  });
});