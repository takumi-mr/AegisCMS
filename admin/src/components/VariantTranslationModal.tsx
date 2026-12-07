import React, { useState } from 'react';
import { Package, Trash2 } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { ProductVariant, VariantTranslation } from '../types';
import { Button } from './ui/Button';
import { Field } from './ui/Field';
import { Modal } from './ui/Modal';
import styles from './Shop.module.css';

interface VariantTranslationModalProps {
  variant: ProductVariant;
  /** The languages to translate into (without the default language) */
  locales: string[];
  /** The translations of this variant that exist */
  translations: VariantTranslation[];
  onSave: (
    locale: string,
    payload: { title: string; attributes: Record<string, string> }
  ) => Promise<void>;
  onDelete: (locale: string) => Promise<void>;
  onClose: () => void;
}

interface LocaleFormProps {
  variant: ProductVariant;
  locale: string;
  translation: VariantTranslation | undefined;
  onSave: VariantTranslationModalProps['onSave'];
  onDelete: VariantTranslationModalProps['onDelete'];
}

/** The name and the attribute labels of a variant in one language */
const LocaleForm: React.FC<LocaleFormProps> = ({
  variant,
  locale,
  translation,
  onSave,
  onDelete,
}) => {
  const { t } = useTranslation();
  const [title, setTitle] = useState(translation?.title ?? '');
  const [attributes, setAttributes] = useState<Record<string, string>>(
    translation?.attributes ?? {}
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (err) {
      setError(
        err instanceof Error && err.message ? err.message : t('api.variantTranslationsFailed')
      );
    } finally {
      setBusy(false);
    }
  };

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    void run(() => onSave(locale, { title: title.trim(), attributes }));
  };

  return (
    <form onSubmit={handleSubmit} className={styles.form} aria-label={locale}>
      <Field as="label" label={t('products.variants.translatedName', { locale })}>
        <input
          value={title}
          onChange={(e) => setTitle(e.target.value)}
          placeholder={variant.title}
          required
        />
      </Field>
      {Object.entries(variant.attributes).map(([key, value]) => (
        <Field
          as="label"
          key={key}
          label={t('products.variants.translatedAttribute', { key, value })}
        >
          <input
            value={attributes[key] ?? ''}
            onChange={(e) => setAttributes((prev) => ({ ...prev, [key]: e.target.value }))}
            placeholder={value}
          />
        </Field>
      ))}
      {error && <span className={styles.formError}>{error}</span>}
      <div className={styles.formActions}>
        <div>
          {translation && (
            <Button
              type="button"
              danger
              disabled={busy}
              onClick={() => void run(() => onDelete(locale))}
            >
              <Trash2 size={14} />
              <span>{t('products.variants.deleteTranslation')}</span>
            </Button>
          )}
        </div>
        <div>
          <Button type="submit" variant="primary" disabled={busy || !title.trim()}>
            <span>{busy ? t('common.saving') : t('common.save')}</span>
          </Button>
        </div>
      </div>
    </form>
  );
};

/** Translates the name and the attribute labels of a variant, one form per language */
export const VariantTranslationModal: React.FC<VariantTranslationModalProps> = ({
  variant,
  locales,
  translations,
  onSave,
  onDelete,
  onClose,
}) => {
  const { t } = useTranslation();
  return (
    <Modal
      title={t('products.variants.translateTitle', { title: variant.title })}
      icon={<Package size={18} />}
      onClose={onClose}
      flush
    >
      <div className={styles.form}>
        <span className={styles.hint}>{t('products.variants.translateHint')}</span>
        {locales.length === 0 && (
          <span className={styles.hint}>{t('products.variants.noTranslationTargets')}</span>
        )}
        {locales.map((locale) => (
          <LocaleForm
            // A saved or deleted translation changes the form's initial values
            key={`${locale}:${translations.find((tr) => tr.locale === locale)?.updated_at ?? ''}`}
            variant={variant}
            locale={locale}
            translation={translations.find((tr) => tr.locale === locale)}
            onSave={onSave}
            onDelete={onDelete}
          />
        ))}
      </div>
    </Modal>
  );
};
