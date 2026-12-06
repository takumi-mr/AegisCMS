import React, { useRef, useState } from 'react';
import { Languages, Plus, Tags } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { aegisApi } from '../api/client';
import type { ContentItem, ContentSummary } from '../types';
import { categoryColor } from '../utils/category';
import { Button } from './ui/Button';
import { Field, FieldRow } from './ui/Field';
import { LocaleValuesEditor, type LocaleValue } from './LocaleValuesEditor';
import { useI18nInfo } from '../utils/useI18nInfo';
import styles from './CategoryManager.module.css';

const DEFAULT_COLOR = '#6366f1';

interface CategoryManagerProps {
  categories: ContentSummary[];
  /** False for viewers: creating categories needs the editor role */
  canCreate: boolean;
  /** Called after a category is created so the parent can add it to its list */
  onCreated: (category: ContentItem) => void;
  /** Reports a saved translation */
  onShowToast?: (message: string, type?: 'success' | 'error') => void;
}

const toSlug = (value: string): string =>
  value
    .toLowerCase()
    .replace(/[^a-z0-9-]+/g, '-')
    .replace(/^-|-$/g, '');

export const CategoryManager: React.FC<CategoryManagerProps> = ({
  categories,
  canCreate,
  onCreated,
  onShowToast,
}) => {
  const { t } = useTranslation();
  const [title, setTitle] = useState<string>('');
  const [slug, setSlug] = useState<string>('');
  const [slugEdited, setSlugEdited] = useState<boolean>(false);
  const [description, setDescription] = useState<string>('');
  const [color, setColor] = useState<string>(DEFAULT_COLOR);
  const [isSaving, setIsSaving] = useState<boolean>(false);
  const [error, setError] = useState<string | null>(null);
  const titleRef = useRef<HTMLInputElement>(null);
  // The category whose translations are open, with the values per language (only with `[i18n]`)
  const i18nInfo = useI18nInfo();
  const [translating, setTranslating] = useState<ContentSummary | null>(null);
  const [localized, setLocalized] = useState<Record<string, LocaleValue>>({});
  const [existing, setExisting] = useState<Record<string, ContentSummary>>({});
  const [savingTranslations, setSavingTranslations] = useState<boolean>(false);
  const [translationError, setTranslationError] = useState<string | null>(null);

  const openTranslations = async (category: ContentSummary) => {
    if (translating?.id === category.id) {
      setTranslating(null);
      return;
    }
    setTranslating(category);
    setLocalized({});
    setExisting({});
    setTranslationError(null);
    try {
      const found = await aegisApi.listTranslations('category', category.id);
      setExisting(Object.fromEntries(found.map((f) => [f.locale ?? '', f])));
      setLocalized(
        Object.fromEntries(
          found.map((f) => [
            f.locale ?? '',
            {
              name: f.title,
              slug: f.slug,
              description: typeof f.fields?.description === 'string' ? f.fields.description : '',
            },
          ])
        )
      );
    } catch (err) {
      setTranslationError(err instanceof Error ? err.message : t('api.translationsFailed'));
    }
  };

  /** Creates (and publishes) or updates the translation of each language that has a title */
  const saveTranslations = async () => {
    if (!translating || !i18nInfo) return;
    setSavingTranslations(true);
    setTranslationError(null);
    try {
      for (const locale of i18nInfo.locales) {
        const value = localized[locale];
        const translatedTitle = value?.name.trim() ?? '';
        if (!translatedTitle) continue;
        const translatedSlug = value?.slug?.trim() || toSlug(translatedTitle) || translating.slug;
        const fields = { description: value?.description.trim() || null };
        const current = existing[locale];
        const base = current
          ? await aegisApi.getContent('category', current.id)
          : await aegisApi.createTranslation('category', translating.id, locale, {
              title: translatedTitle,
              slug: translatedSlug,
              fields,
            });
        await aegisApi.updateContent('category', base.id, {
          title: translatedTitle,
          slug: translatedSlug,
          status: 'published',
          blocks: base.blocks,
          fields,
        });
      }
      onShowToast?.(t('translations.categorySaved', { title: translating.title }));
      setTranslating(null);
    } catch (err) {
      setTranslationError(err instanceof Error ? err.message : t('categories.failed'));
    } finally {
      setSavingTranslations(false);
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!title.trim() || !slug.trim()) {
      setError(t('categories.required'));
      return;
    }
    if (categories.some((c) => c.slug === slug.trim())) {
      setError(t('categories.duplicate', { slug: slug.trim() }));
      return;
    }

    setIsSaving(true);
    setError(null);
    try {
      const created = await aegisApi.createCategory({
        title: title.trim(),
        slug: slug.trim(),
        status: 'published',
        fields: { description: description.trim() || null, color },
      });
      setTitle('');
      setSlug('');
      setSlugEdited(false);
      setDescription('');
      setColor(DEFAULT_COLOR);
      onCreated(created);
      titleRef.current?.focus();
    } catch (err) {
      setError(err instanceof Error ? err.message : t('categories.failed'));
    } finally {
      setIsSaving(false);
    }
  };

  return (
    <main className={styles.main}>
      <div className={styles.column}>
        <div className={styles.title}>
          <Tags size={22} />
          <h1>{t('categories.title')}</h1>
          <span className={styles.count}>{categories.length}</span>
        </div>
        <p className={styles.description}>{t('categories.description')}</p>

        <div className={styles.list}>
          {categories.map((category) => (
            <div key={category.id} className={styles.row}>
              <span
                className={styles.swatch}
                style={{ background: categoryColor(category) ?? 'var(--border-medium)' }}
              />
              <div className={styles.rowMain}>
                <div className={styles.rowTitle}>{category.title}</div>
                {typeof category.fields?.description === 'string' &&
                  category.fields.description && (
                    <div className={styles.rowDescription}>{category.fields.description}</div>
                  )}
              </div>
              <span className={styles.rowSlug}>/{category.slug}</span>
              {canCreate && i18nInfo && (
                <Button
                  variant="tool"
                  aria-expanded={translating?.id === category.id}
                  aria-label={`${t('translations.categoryEdit')}: ${category.title}`}
                  onClick={() => void openTranslations(category)}
                >
                  <Languages size={14} />
                  <span>{t('translations.categoryEdit')}</span>
                </Button>
              )}
            </div>
          ))}
          {categories.length === 0 && <div className={styles.empty}>{t('categories.empty')}</div>}
        </div>

        {translating && i18nInfo && (
          <div className={styles.form}>
            <div className={styles.formTitle}>
              {t('translations.categoryEdit')}: {translating.title}
            </div>
            <LocaleValuesEditor
              locales={i18nInfo.locales}
              values={localized}
              asTitle
              withSlug
              hint={t('translations.categoryHint')}
              placeholders={{
                name: translating.title,
                slug: translating.slug,
                description:
                  typeof translating.fields?.description === 'string'
                    ? translating.fields.description
                    : '',
              }}
              onChange={(locale, patch) =>
                setLocalized((prev) => ({
                  ...prev,
                  [locale]: { ...(prev[locale] ?? { name: '', description: '' }), ...patch },
                }))
              }
            />
            {translationError && <div className={styles.error}>{translationError}</div>}
            <div className={styles.formActions}>
              <Button type="button" onClick={() => setTranslating(null)}>
                {t('common.cancel')}
              </Button>
              <Button
                type="button"
                variant="primary"
                disabled={savingTranslations}
                onClick={() => void saveTranslations()}
              >
                {t('translations.categorySave')}
              </Button>
            </div>
          </div>
        )}

        {canCreate ? (
          <form className={styles.form} onSubmit={handleSubmit}>
            <div className={styles.formTitle}>{t('categories.new')}</div>
            <FieldRow>
              <Field label={t('categories.fieldTitle')}>
                <input
                  ref={titleRef}
                  value={title}
                  onChange={(e) => {
                    setTitle(e.target.value);
                    if (!slugEdited) setSlug(toSlug(e.target.value));
                  }}
                  placeholder={t('categories.titlePlaceholder')}
                  maxLength={100}
                  aria-label={t('categories.titleAria')}
                />
              </Field>
              <Field label={t('categories.fieldSlug')}>
                <input
                  value={slug}
                  onChange={(e) => {
                    setSlug(e.target.value);
                    setSlugEdited(true);
                  }}
                  placeholder={t('categories.slugPlaceholder')}
                  aria-label={t('categories.slugAria')}
                />
              </Field>
              <Field as="label" label={t('categories.fieldColor')} className={styles.colorField}>
                <input
                  type="color"
                  value={color}
                  onChange={(e) => setColor(e.target.value)}
                  aria-label={t('categories.colorAria')}
                />
              </Field>
            </FieldRow>
            <Field label={t('categories.fieldDescription')}>
              <input
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                placeholder={t('categories.optional')}
                aria-label={t('categories.descriptionAria')}
              />
            </Field>
            {error && <div className={styles.error}>{error}</div>}
            <div className={styles.formActions}>
              <Button type="submit" variant="primary" disabled={isSaving}>
                <Plus size={16} />
                <span>{isSaving ? t('categories.creating') : t('categories.create')}</span>
              </Button>
            </div>
          </form>
        ) : (
          <div className={styles.notice}>{t('categories.readOnly')}</div>
        )}
      </div>
    </main>
  );
};
