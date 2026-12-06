import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, userEvent, within } from 'storybook/test';
import { TranslationPanel } from './TranslationPanel';

const translation = {
  id: 'tr-1',
  content_type: 'article',
  title: 'Hello',
  slug: 'hello',
  status: 'draft' as const,
  locale: 'en',
  source_id: 'src-1',
  created_at: '2026-10-24T09:00:00Z',
  updated_at: '2026-10-24T09:00:00Z',
};

const meta = {
  title: 'Content/TranslationPanel',
  component: TranslationPanel,
  args: {
    defaultLocale: 'ja',
    locales: ['en', 'fr'],
    currentLocale: 'ja',
    translations: [translation],
    onOpenSource: fn(),
    onOpenTranslation: fn(),
    onCreate: fn(),
  },
} satisfies Meta<typeof TranslationPanel>;

export default meta;
type Story = StoryObj<typeof meta>;

export const OnSource: Story = {
  play: async ({ canvasElement, args }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole('button', { name: /\(en\)/ }));
    await expect(args.onOpenTranslation).toHaveBeenCalledWith('tr-1');
    await userEvent.click(canvas.getByRole('button', { name: /\(fr\)/ }));
    await expect(args.onCreate).toHaveBeenCalledWith('fr');
  },
};

export const OnOutdatedTranslation: Story = {
  args: {
    currentLocale: 'en',
    outdated: true,
    sourcePublished: false,
    sourceTitle: 'こんにちは',
    sourceText: '# こんにちは\n\n本文',
  },
  play: async ({ canvasElement, args }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText(/本文/)).toBeVisible();
    await userEvent.click(canvas.getByRole('button', { name: /open the source|原文を開く/i }));
    await expect(args.onOpenSource).toHaveBeenCalled();
  },
};

export const AutoTranslate: Story = {
  args: {
    autoTranslate: true,
    translations: [],
    jobs: [
      { locale: 'en', status: 'pending', attempts: 0, updated_at: '2026-10-24T09:00:00Z' },
      {
        locale: 'fr',
        status: 'failed',
        attempts: 5,
        last_error: 'provider is down',
        updated_at: '2026-10-24T09:00:00Z',
      },
    ],
    onAutoTranslate: fn(),
  },
  play: async ({ canvasElement, args }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByRole('status')).toBeVisible();
    await expect(canvas.getByText(/provider is down/)).toBeVisible();
    await userEvent.click(canvas.getByRole('button', { name: /(retry|やり直す) \(fr\)/i }));
    await expect(args.onAutoTranslate).toHaveBeenLastCalledWith(['fr']);
    const all = canvas.getByRole('button', { name: /^(translate automatically|自動翻訳)$/i });
    await userEvent.click(all);
    await expect(args.onAutoTranslate).toHaveBeenLastCalledWith();
  },
};

export const Loading: Story = { args: { loading: true } };
