import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, userEvent, waitFor, within } from 'storybook/test';
import { mockApi, type MockHandler } from '../../.storybook/mockApi';
import type {
  ContentItem,
  I18nInfo,
  ProductVariant,
  ShopConfig,
  VariantTranslation,
} from '../types';
import { ProductManager } from './ProductManager';

const shopConfig = {
  enabled: true,
  members_enabled: true,
  reviews_enabled: true,
  currency: 'jpy',
  product_type: 'product',
  provider: 'manual',
} satisfies ShopConfig;

const handler: MockHandler = (req) => (req.path === '/shop/config' ? shopConfig : undefined);

const meta = {
  beforeEach: () => mockApi(handler),
  title: 'Commerce/ProductManager',
  component: ProductManager,
  args: { categories: [], onShowToast: fn() },
} satisfies Meta<typeof ProductManager>;
export default meta;
type Story = StoryObj<typeof meta>;
export const EmptyCatalog: Story = {};

const mug: ContentItem = {
  id: 'p1',
  content_type: 'product',
  title: 'マグ',
  slug: 'mug',
  status: 'published',
  blocks: [],
  rendered_html: '',
  created_at: '2026-11-01T00:00:00Z',
  updated_at: '2026-11-01T00:00:00Z',
  fields: { price: 1200, stock: 3, sku: 'MUG' },
};

const mugEn: ContentItem = {
  ...mug,
  id: 'p1-en',
  title: 'Mug',
  slug: 'mug-en',
  status: 'draft',
  locale: 'en',
  source_id: 'p1',
};

const redVariant: ProductVariant = {
  id: 'v1',
  product_id: 'p1',
  sku: null,
  title: '赤',
  price_override: null,
  stock: 5,
  attributes: { color: '赤' },
  position: 0,
  created_at: '2026-11-01T00:00:00Z',
  updated_at: '2026-11-01T00:00:00Z',
};

/** A site in Japanese with English: one product, its English draft, one variant */
const multilingualApi = () => {
  let variantTranslations: VariantTranslation[] = [];
  const i18n = {
    enabled: true,
    default_locale: 'ja',
    locales: ['en'],
  } satisfies I18nInfo;
  return mockApi((req) => {
    if (req.path === '/shop/config') return shopConfig;
    if (req.path === '/i18n') return i18n;
    if (req.path === '/contents/product' && req.method === 'GET') {
      return { contents: [mug], total: 1, limit: 25, offset: 0 };
    }
    if (req.path === '/contents/product/p1') return mug;
    if (req.path === '/contents/product/p1-en') return mugEn;
    if (req.path === '/contents/product/p1/translations') return [mugEn];
    if (req.path === '/contents/product/p1/variants') return [redVariant];
    if (req.path === '/contents/product/p1/variants/translations') return variantTranslations;
    const put = req.path.match(/^\/contents\/product\/p1\/variants\/v1\/translations\/(\w+)$/);
    if (put && req.method === 'PUT') {
      const body = req.body as { title: string; attributes: Record<string, string> };
      const saved = {
        variant_id: 'v1',
        locale: put[1],
        ...body,
        updated_at: '2026-11-02T00:00:00Z',
      };
      variantTranslations = [saved];
      return saved;
    }
    if (req.path === '/schemas') return [];
    return undefined;
  });
};

export const TranslatesAVariant: Story = {
  beforeEach: multilingualApi,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole('button', { name: 'Edit マグ' }));

    // The product form lists the languages and the variants, each with a translate button
    const body = within(canvasElement.ownerDocument.body);
    await body.findByRole('heading', { name: 'Translations' });
    await userEvent.click(await body.findByRole('button', { name: 'Translate' }));

    const form = await body.findByRole('form', { name: 'en' });
    const name = within(form).getByLabelText('Name (en)');
    await userEvent.type(name, 'Red');
    await userEvent.type(within(form).getByLabelText(/color \(source: 赤\)/), 'Red');
    await userEvent.click(within(form).getByRole('button', { name: 'Save' }));
    // The saved translation can be deleted (the form is drawn again with it)
    await expect(await body.findByRole('button', { name: 'Delete translation' })).toBeVisible();
  },
};

export const ATranslationSharesTheStock: Story = {
  beforeEach: multilingualApi,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole('button', { name: 'Edit マグ' }));
    const body = within(canvasElement.ownerDocument.body);
    await body.findByRole('heading', { name: 'Translations' });
    // Opening the English product: the shared values are locked and say so
    await userEvent.click(await body.findByRole('button', { name: 'Open (en)' }));
    await waitFor(() =>
      expect(body.getAllByText(/edit them on the source product/).length).toBeGreaterThan(0)
    );
    await expect(body.getByLabelText(/Price/)).toBeDisabled();
  },
};
