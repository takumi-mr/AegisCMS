import type { BaseContentItem, BlockNode, ContentStatus, CreateArticlePayload } from './schemas';
export * from './schemas';

export interface FieldDefinition {
  name: string;
  type: string;
  required: boolean;
  nullable: boolean;
  unique: boolean;
  index: boolean;
  max_length?: number;
  target?: string;
  indexed_paths: string[];
  /** Whether the public delivery API returns the field (default: true) */
  public: boolean;
  /** Whether each language has its own value; other fields are shared and edited on the source */
  translatable?: boolean;
}

/** The languages of the site (`GET /api/v1/i18n`) */
export interface I18nInfo {
  enabled: boolean;
  /** The language of source items (empty unless enabled) */
  default_locale: string;
  /** The languages to translate into (without the default language) */
  locales: string[];
  /** A translation provider is set, so the editor can translate automatically */
  auto_translate?: boolean;
}

export interface TranslationJob {
  locale: string;
  /** `pending` (waiting or being translated) or `failed` */
  status: 'pending' | 'failed';
  attempts: number;
  last_error?: string | null;
  updated_at: string;
}

export interface SchemaDefinition {
  content_type: string;
  label: string;
  description?: string;
  fields: FieldDefinition[];
  /** URL prefix of the public pages (e.g. `/news`). Unset: `/articles` for article, none for other types */
  public_path?: string | null;
}

/** The stored content of one saved version (`GET .../versions/{revision}`) */
export interface ContentVersionDetail {
  revision: number;
  created_at: string;
  created_by?: string | null;
  change_note?: string | null;
  title: string;
  slug: string;
  blocks: BlockNode[];
  fields?: Record<string, unknown>;
}

/**
 * Content item as returned by the content API.
 * Schema-specific custom fields are returned under `fields` and resolved relations under `relations`.
 */
export type ContentItem = BaseContentItem;
/**
 * A content item in a list (`GET /contents/{type}?view=summary`): no blocks and no rendered HTML,
 * with a short `excerpt`. A full `ContentItem` is also a valid summary.
 */
export type ContentSummary = Omit<ContentItem, 'blocks' | 'rendered_html' | 'comments_open'> & {
  excerpt?: string;
  /** A source item of a multilingual site: the state of each translation (a language without one is left out) */
  translations?: { locale: string; status: string; outdated: boolean }[];
};
/** A managed tag (`/api/v1/tags`); `usage` (the number of contents it is on) is in lists only */
export interface Tag {
  id: string;
  slug: string;
  name: string;
  description: string | null;
  usage?: number;
  created_at: string;
  updated_at: string;
}
export type CreateContentPayload = CreateArticlePayload;

export type AuditAction =
  | 'content.create'
  | 'content.update'
  | 'content.delete'
  | 'content.publish'
  | 'content.unpublish'
  | 'content.review'
  | 'session.create'
  | 'session.delete'
  | 'storage.upload'
  | 'storage.delete'
  | 'plugin.error'
  | 'audit.purge'
  | 'access.denied'
  | 'theme.switch'
  | 'site.update'
  | 'seo.update'
  | 'headers.update'
  | 'redirect.create'
  | 'redirect.update'
  | 'redirect.delete'
  | 'newsletter.send'
  | 'newsletter.delete'
  | 'notice.create'
  | 'notice.update'
  | 'notice.delete'
  | 'user.create'
  | 'user.update'
  | 'user.delete'
  | 'user.register'
  | 'order.create'
  | 'order.update'
  | 'purchase.create'
  | 'purchase.update'
  | 'notification.send'
  | 'plugin.settings_update'
  | 'plugin.enable'
  | 'plugin.disable'
  | 'plugin.reorder'
  | 'plugin.reset'
  | 'comment.create'
  | 'comment.moderate'
  | 'comment.update'
  | 'comment.delete'
  | 'comment.settings_update'
  | 'forum.category.create'
  | 'forum.category.update'
  | 'forum.category.delete'
  | 'forum.thread.create'
  | 'forum.thread.pin'
  | 'forum.thread.lock'
  | 'forum.thread.delete'
  | 'forum.post.create'
  | 'forum.post.delete'
  | 'forum.moderate'
  | 'forum.settings_update'
  | 'forum.report.create'
  | 'forum.report.resolve'
  | 'contact.update'
  | 'contact.delete'
  | 'notification.template_update'
  | 'notification.queue_update'
  | 'tag.create'
  | 'tag.update'
  | 'tag.delete'
  | 'content.tags';

export type AuditOutcome = 'success' | 'failure' | 'denied';

export interface AuditEvent {
  id: string;
  occurred_at: string;
  action: AuditAction;
  outcome: AuditOutcome;
  actor: { user_id: string; role: string } | null;
  resource_type: string | null;
  resource_id: string | null;
  ip: string | null;
  user_agent: string | null;
  details: Record<string, unknown>;
}

export interface AuditLogQuery {
  action?: string;
  outcome?: string;
  actor_id?: string;
  resource_type?: string;
  resource_id?: string;
  since?: string;
  until?: string;
  limit?: number;
  offset?: number;
}

export interface AuditLogPage {
  items: AuditEvent[];
  limit: number;
  offset: number;
  /** Retention in days, or null when audit events are kept forever */
  retention_days: number | null;
}

/** Stored asset returned by `POST /api/v1/storage/upload` */
export interface StorageMeta {
  key: string;
  url: string;
  size: number;
  content_type: string;
}

/** Uploaded file listed by `GET /api/v1/storage/objects` */
export interface StorageObject extends StorageMeta {
  /** RFC 3339 timestamp, or null when the storage backend does not report one */
  last_modified: string | null;
}

export interface StorageObjectQuery {
  /** Key prefix, e.g. `2026/10/` */
  prefix?: string;
  /** Mime type prefix, e.g. `image/` */
  content_type?: string;
  /** Case-insensitive substring of the key */
  q?: string;
  limit?: number;
  offset?: number;
  /** Include avatar images (`avatars/`); defaults to false unless prefix starts with "avatars" */
  include_avatars?: boolean;
}

export interface StorageObjectPage {
  /** Newest first */
  objects: StorageObject[];
  /** Number of matching objects across all pages */
  total: number;
  limit: number;
  offset: number;
  /** True when the storage holds more files than the server scans for one listing */
  truncated: boolean;
}

/** A saved content item that refers to a stored file (`409` of `DELETE /api/v1/storage/objects/{key}`) */
export interface ObjectReference {
  content_type: string;
  id: string;
  slug: string;
  title: string;
}

export type UserRole = 'admin' | 'editor' | 'reviewer' | 'contributor' | 'viewer';

/** User account returned by the user management API (`/api/v1/users`) */
export interface UserAccount {
  id: string;
  /** Login name (unique, cannot be changed); the session's `user_id` */
  username: string;
  email: string | null;
  display_name: string | null;
  role: UserRole | string;
  disabled: boolean;
  /** True when self-registered and waiting for admin approval */
  pending_approval?: boolean;
  /** Public URL of the avatar image, or null when none is set */
  avatar_url: string | null;
  created_at: string;
  updated_at: string;
  /** True when two-factor authentication (TOTP) is enabled */
  totp_enabled?: boolean;
}

export interface TotpSetupResult {
  secret: string;
  otpauth_url: string;
  qr_code_base64: string;
}

/** An API token as listed (the token itself is only returned when it is created) */
export interface ApiToken {
  id: string;
  name: string;
  /** The start of the token, to tell tokens apart */
  prefix: string;
  /** The highest role the token may use */
  role: 'viewer' | 'contributor' | 'reviewer' | 'editor';
  created_at: string;
  expires_at: string | null;
  last_used_at: string | null;
}

export interface CreatedApiToken extends ApiToken {
  /** The token itself. Only returned once, when it is created */
  token: string;
}

export interface Enable2faResult {
  enabled: boolean;
  backup_codes: string[];
}

export interface LoginMfaChallenge {
  mfa_required: true;
  challenge_token: string;
  user_id: string;
}

export type LoginResponse = SessionInfo | LoginMfaChallenge;

/** Body of `POST /api/v1/users` */
export interface CreateUserPayload {
  username: string;
  password: string;
  role: UserRole;
  email?: string;
  display_name?: string;
}

/**
 * Body of `PATCH /api/v1/users/{username}`; omitted fields stay as they are and an empty
 * `email` / `display_name` clears it. `role` / `disabled` are for admins editing someone else,
 * and changing one's own password needs `current_password`.
 */
export interface UpdateUserPayload {
  email?: string;
  display_name?: string;
  role?: UserRole;
  disabled?: boolean;
  password?: string;
  current_password?: string;
}

/** A single sign-on button: its label and the server URL that starts the sign-in */
export interface SsoProvider {
  display_name: string;
  login_url: string;
}

/** Sign-in methods offered by the server (`GET /api/v1/auth/providers`) */
export interface AuthProviders {
  local: boolean;
  /** Single sign-on with OpenID Connect, or null when it is not enabled */
  oidc: SsoProvider | null;
  /** Single sign-on with SAML 2.0, or null when it is not enabled; missing on older servers */
  saml?: SsoProvider | null;
  /** Self-registration (`[auth.registration]`); missing on older servers */
  registration?: boolean;
  /** Password reset via email (`[auth.password_reset]`) */
  password_reset?: boolean;
  /** Invite links (`[auth.invitation]`) */
  invitation?: boolean;
}

/** Body of `POST /api/v1/auth/registration` */
export interface RegistrationPayload {
  username: string;
  email: string;
  password: string;
  display_name?: string;
}

/** Response of `POST /api/v1/auth/registration/verify` */
export interface RegistrationResult {
  /** `active`: can sign in now; `pending_approval`: disabled until an admin enables it */
  status: 'active' | 'pending_approval';
  username: string;
}

/** Invitation info returned by `GET /api/v1/auth/invitations/info?token=...` */
export interface InvitationInfo {
  valid: boolean;
  email: string;
  role: string;
  display_name: string | null;
}

/** Body of `POST /api/v1/auth/invitations` */
export interface CreateInvitationPayload {
  email: string;
  role: string;
  display_name?: string;
}

/** Body of `POST /api/v1/auth/invitations/accept` */
export interface AcceptInvitePayload {
  token: string;
  username: string;
  password: string;
  display_name?: string;
}

/** Session returned by `POST /api/v1/auth/session` (login) and `GET /api/v1/auth/session` */
export interface SessionInfo {
  /** Bearer token (`ses_...`) */
  id: string;
  /** Username of the logged-in user */
  user_id: string;
  role: UserRole | string;
  created_at: string;
  expires_at: string;
  metadata: {
    provider?: string;
    display_name?: string;
    email?: string;
    [key: string]: unknown;
  };
}

/** Body of `POST /api/v1/preview` */
export interface PreviewRequest {
  /** Schema whose theme template renders the page (`article` → `article.html`) */
  content_type: string;
  title: string;
  slug: string;
  /** Custom fields, e.g. `category_id` */
  fields: Record<string, unknown>;
  /** Who to preview as: `staff` (default, the full text), `guest` or `member:<level>` */
  viewer?: string;
  /** 32 lowercase hex digits naming where the server keeps the themed page (see `page_url`) */
  frame_key?: string;
  /** Same, for the body HTML (see `body_url`); a different name from `frame_key` */
  body_frame_key?: string;
  blocks: BlockNode[];
}

/** Text in a plugin manifest: one string, or one per language (`{ "en": ..., "ja": ... }`) */
export type LocalizedText = string | Record<string, string>;

export type PluginBlockFieldType =
  'string' | 'text' | 'url' | 'number' | 'boolean' | 'select' | 'image' | 'list';

/** An input of a plugin's custom block; its value goes to `attributes[name]` */
export interface PluginBlockField {
  name: string;
  type: PluginBlockFieldType;
  label: LocalizedText;
  required?: boolean;
  default?: unknown;
  options?: { value: string; label: LocalizedText }[];
  placeholder?: LocalizedText;
  help?: LocalizedText;
  /** `list` only: the inputs of one item. The value is an array of objects keyed by these names */
  fields?: PluginBlockField[];
  /** `list` only: the most items (1 to 100; 100 when omitted) */
  max_items?: number;
}

/** A custom block an enabled plugin provides (`GET /api/v1/blocks`) */
export interface PluginBlockDefinition {
  /** Block name stored in the body: `<plugin>/<block>` */
  name: string;
  plugin: string;
  plugin_display_name: string;
  label: LocalizedText;
  description?: LocalizedText;
  fields: PluginBlockField[];
  /** Shows a "refresh" button that runs the block through the plugin again with `refresh: true` */
  refreshable?: boolean;
}

/** Returned by `POST /api/v1/preview` */
export interface PreviewResult {
  /** Same body HTML the published page shows for these blocks */
  html: string;
  /** The whole themed page (null when the template failed; see `warnings`) */
  page_html: string | null;
  /** Where the server serves the themed page (relative to the API), when `frame_key` was sent */
  page_url: string | null;
  /** Where the server serves the body HTML as a small document, when `body_frame_key` was sent */
  body_url: string | null;
  /** Blocks after the heading-id pipeline and plugin `transform-content-ast` hooks */
  blocks: BlockNode[];
  /** E.g. a plugin hook that failed (the preview then shows the built-in pipeline's result) */
  warnings: string[];
}

export type ThemeAuthor =
  | string
  | {
      name: string;
      email?: string;
      url?: string;
    };

export interface ThemeManifest {
  id: string;
  name: string;
  version: string;
  description: string;
  author: ThemeAuthor;
  license?: string;
  preview_image?: string;
  tags: string[];
  homepage?: string;
  repository?: string;
  min_aegis_version?: string;
  /** Hosts the theme loads styles, fonts or images from (added to the public pages' CSP) */
  csp?: {
    style_domains?: string[];
    font_domains?: string[];
    img_domains?: string[];
  } | null;
}

export interface ThemeInfo extends ThemeManifest {
  is_active: boolean;
  has_templates: boolean;
  has_assets: boolean;
  preview_url?: string;
}

export type OrderStatus =
  'pending_payment' | 'paid' | 'shipped' | 'completed' | 'cancelled' | 'refunded';

export interface OrderRefundRecord {
  id: string;
  amount: number;
  currency: string;
  refund_ref: string;
  reason?: string | null;
  created_at: string;
}

export interface RefundOrderPayload {
  amount?: number;
  reason?: string;
  restock?: boolean;
}

/** One order line (product × quantity); prices come from the product, in the currency's minor unit */
export interface OrderLine {
  product_id: string;
  slug: string;
  title: string;
  sku: string | null;
  unit_price: number;
  quantity: number;
  line_total: number;
}

/** Shipping, tax or discount (negative) added by `calculate-order` plugins */
export interface OrderAdjustment {
  kind: string;
  label: string;
  amount: number;
  code: string | null;
  /** Plugin that added it */
  source: string;
}

export interface ShippingAddress {
  name: string;
  postal_code: string;
  region: string;
  city: string;
  line1: string;
  line2: string;
  phone: string;
  country: string;
}

/** Order as staff see it (`GET /api/v1/orders`) */
export interface Order {
  id: string;
  /** Number shown to the member */
  number: string;
  status: OrderStatus;
  currency: string;
  lines: OrderLine[];
  adjustments: OrderAdjustment[];
  subtotal: number;
  total: number;
  customer_name: string;
  customer_email: string;
  shipping_address: ShippingAddress | null;
  coupon_code: string | null;
  payment_provider: string;
  payment_ref: string | null;
  transaction_id: string | null;
  refunded_amount: number;
  refunds: OrderRefundRecord[];
  payment_instructions: string | null;
  /** Deadline of an unpaid order's stock reservation */
  expires_at: string | null;
  metadata: Record<string, unknown>;
  note: string | null;
  created_at: string;
  updated_at: string;
  paid_at: string | null;
  /** Whether staff may confirm the payment by hand (payments confirmed by webhook may not) */
  can_mark_paid: boolean;
  can_refund: boolean;
  supports_online_refund: boolean;
}

export interface OrderPage {
  orders: Order[];
  total: number;
  limit: number;
  offset: number;
}

export interface SalesReportDay {
  day: string;
  currency: string;
  orders: number;
  gross: number;
  refunded: number;
}

export interface SalesReport {
  start: string;
  end: string;
  days: SalesReportDay[];
}

/** Dynamic system and runtime settings (`GET` / `PUT /api/v1/system/settings`) */
export interface SystemSettingsValues {
  maintenance_mode: boolean;
  maintenance_message: string;
  max_upload_mb: number;
  cache_enabled: boolean;
  cache_ttl_secs: number;
  registration_enabled: boolean;
  max_login_attempts: number;
  comments_enabled: boolean;
  forum_enabled: boolean;
}

export interface SystemOverrides {
  maintenance_mode: boolean | null;
  maintenance_message: string | null;
  max_upload_mb: number | null;
  cache_enabled: boolean | null;
  cache_ttl_secs: number | null;
  registration_enabled: boolean | null;
  max_login_attempts: number | null;
  comments_enabled: boolean | null;
  forum_enabled: boolean | null;
}

export interface SystemSettingsResponse {
  settings: SystemSettingsValues;
  overrides: SystemOverrides;
  defaults: SystemSettingsValues;
}

export type UpdateSystemSettings = Partial<SystemOverrides>;

/** Name and favicon of the public site (`GET` / `PUT /api/v1/site`) */
export interface SiteSettings {
  /** Set in Admin Studio, or null to use the configuration file's value */
  title: string | null;
  favicon: string | null;
  /** Title and description per language (only the languages that have a value) */
  translations: Record<string, { title?: string; description?: string }>;
  /** Values of the configuration file (`[theme].site_title` / `favicon` / `site_description`) */
  defaults: {
    title: string;
    favicon: string | null;
    description: string;
  };
}

/** The name and description of a tag in one language (`/api/v1/tags/{id}/translations`) */
export interface TagTranslation {
  locale: string;
  name: string;
  description: string | null;
  updated_at: string;
}

/** Order of the previous / next articles */
export type AdjacentOrder = 'published_at' | 'created_at';

/** How the previous and next articles are picked (`GET /api/v1/site/adjacent-articles`) */
export interface AdjacentArticlesSettings {
  /** Set in Admin Studio, or null to use the configuration file's value */
  same_category: boolean | null;
  fallback_to_all: boolean | null;
  order_by: AdjacentOrder | null;
  /** Values of the configuration file (`[adjacent_articles]`) */
  defaults: {
    same_category: boolean;
    fallback_to_all: boolean;
    order_by: AdjacentOrder;
  };
}

/** The URL prefix of one content type's public pages (`GET /api/v1/public-paths`) */
export interface PublicPathEntry {
  content_type: string;
  label: string;
  /** What the server uses now (null: no public pages) */
  running: string | null;
  /** The schema file's value (an article without one is `/articles`) */
  file: string | null;
  /** Set in Admin Studio, or null to use the schema file's value */
  override: string | null;
  /** What is used after the next restart */
  configured: string | null;
  /** `configured` differs from `running` */
  restart_required: boolean;
}

/** SEO and crawler settings (`GET` / `PUT /api/v1/seo`) */
export interface SeoSettings {
  robots_txt: string | null;
  meta_description: string | null;
  meta_keywords: string | null;
  canonical_base_url: string | null;
  og_image: string | null;
  noindex_all: boolean;
  twitter_card: 'summary' | 'summary_large_image' | null;
  defaults: {
    robots_txt: string;
    meta_description: string;
  };
}

export interface CustomHeader {
  name: string;
  value: string;
}

export interface HeaderDefaults {
  content_security_policy: string;
  x_frame_options: string;
  x_content_type_options: string;
  referrer_policy: string;
  permissions_policy: string;
  cross_origin_opener_policy: string;
}

/** HTTP and browser defense headers (`GET` / `PUT /api/v1/headers`) */
export interface HeaderSettings {
  content_security_policy: string | null;
  x_frame_options: string | null;
  x_content_type_options: string | null;
  referrer_policy: string | null;
  permissions_policy: string | null;
  cross_origin_opener_policy: string | null;
  custom_headers: CustomHeader[];
  /** Hosts the administrator allows for generic embed blocks (set here) */
  embed_frame_domains: string[];
  /** `[embed].frame_domains` in the config file (read-only, used together with the above) */
  config_embed_frame_domains: string[];
  /** Whether an enabled plugin accepts the allowed hosts (`capabilities.embed.site_domains`) */
  embed_frame_domains_in_use: boolean;
  defaults: HeaderDefaults;
}

export interface UpdateHeaderSettings {
  content_security_policy?: string | null;
  x_frame_options?: string | null;
  x_content_type_options?: string | null;
  referrer_policy?: string | null;
  permissions_policy?: string | null;
  cross_origin_opener_policy?: string | null;
  custom_headers?: CustomHeader[];
  /** Omit to keep the current list; `[]` clears it */
  embed_frame_domains?: string[];
}

/** A notification kind with built-in sample values (`GET /api/v1/notifications`) */
export interface NotificationKindInfo {
  kind: string;
  /** Has a template for a specific person (member, author…) */
  person: boolean;
  /** Has a template for the staff (its own or the shared one) */
  staff: boolean;
  /** Listed in `[notifications].disabled_events` */
  disabled: boolean;
}

/** Notification setup and queue counts (`GET /api/v1/notifications`) */
export interface NotificationStatus {
  enabled: boolean;
  channels: string[];
  locale: string;
  html: boolean;
  /** The queue is kept in the database (`[notifications.queue].persistent`) */
  persistent: boolean;
  max_attempts: number;
  /** `[notifications.email].staff_recipients` is set */
  staff_recipients: boolean;
  queue: { pending: number; failed: number };
  kinds: NotificationKindInfo[];
}

export type NotificationQueueStatus = 'pending' | 'failed';

export interface NotificationQueueItem {
  id: string;
  kind: string;
  channel: string;
  /** Email address, or `staff` */
  recipient: string;
  subject: string;
  status: NotificationQueueStatus;
  attempts: number;
  last_error: string | null;
  next_attempt_at: string;
  /** A server is sending it right now */
  sending: boolean;
  created_at: string;
  updated_at: string;
}

export interface NotificationQueuePage {
  items: NotificationQueueItem[];
  total: number;
}

/** Where a notification template comes from */
export type NotificationTemplateSource = 'custom' | 'file' | 'builtin';

export interface NotificationTemplateInfo {
  name: string;
  source: NotificationTemplateSource;
}

export interface NotificationTemplateBody {
  source: NotificationTemplateSource;
  content: string;
}

export interface NotificationTemplateDetail {
  name: string;
  /** The template in use (null: none yet, a new one can be written) */
  current: NotificationTemplateBody | null;
  /** What applies after resetting the edit (file or built-in) */
  default: NotificationTemplateBody | null;
}

export interface NotificationPreview {
  subject: string;
  body: string;
  html: string | null;
  /** Where the server serves `html` (relative to the API), when `frame_key` was sent */
  html_url: string | null;
}

export interface NotificationTestDelivery {
  channel: string;
  recipient: string;
  subject: string;
  ok: boolean;
  error: string | null;
}

export interface UpdateSeoSettingsPayload {
  robots_txt?: string | null;
  meta_description?: string | null;
  meta_keywords?: string | null;
  canonical_base_url?: string | null;
  og_image?: string | null;
  noindex_all?: boolean;
  twitter_card?: 'summary' | 'summary_large_image' | null;
}

/** Public shop settings (`GET /api/v1/shop/config`) */
/** A product review; `pending` waits for approval, `spam` / `trash` are not shown */
export type ReviewStatus = 'pending' | 'approved' | 'spam' | 'trash';

export type ReviewBulkAction = 'approve' | 'pending' | 'spam' | 'trash' | 'delete';

export interface AdminReview {
  id: string;
  product_id: string;
  order_id: string;
  member_id: string | null;
  /** Empty for a member who deleted the account (the review stays, anonymous) */
  author_name: string;
  author_email: string;
  /** 1..=5 */
  rating: number;
  title: string;
  body: string;
  status: ReviewStatus;
  /** 1 when the author paid an order with the product */
  verified_purchase: number;
  reply: string | null;
  replied_at: string | null;
  rejection_reason: string | null;
  created_at: string;
  updated_at: string;
}

export interface ReviewPage {
  reviews: AdminReview[];
  total: number;
}

/** A shop member account (`[members]`); never carries the password hash */
export type MemberStatus = 'active' | 'suspended' | 'unverified';

export interface AdminMember {
  id: string;
  email: string;
  name: string;
  /** Public name (shown with reviews and forum posts); null until the member sets one */
  nickname: string | null;
  /** Public URL of the profile picture; null until the member sets one */
  avatar_url: string | null;
  phone: string | null;
  status: MemberStatus;
  /** Access level (one of `[members].levels`); gates members-only content */
  level: string;
  shipping_address: ShippingAddress | null;
  created_at: string;
  updated_at: string;
  last_login_at: string | null;
}

export interface MemberPage {
  members: AdminMember[];
  total: number;
}

/** An order as the member detail lists it (a summary of the stored order) */
export interface MemberOrderSummary {
  id: string;
  number: string;
  status: OrderStatus;
  currency: string;
  total: number;
  created_at: string;
}

/** A member's purchase of one article or page (`[members.purchase]`) */
export interface MemberPurchase {
  id: string;
  content_type: string;
  content_id: string;
  /** Null when the content is gone */
  title: string | null;
  url: string | null;
  /** Smallest currency unit; 0 for a grant by an admin */
  amount: number;
  currency: string;
  status: 'pending' | 'paid' | 'refunded' | 'cancelled' | 'revoked';
  created_at: string;
  paid_at: string | null;
  /** Granted by an admin, not paid */
  manual: boolean;
}

export interface MemberSubscription {
  id: string;
  plan_id: string;
  plan_label: string | null;
  level: string;
  status: 'active' | 'past_due' | 'cancelled';
  current_period_end: string;
  cancel_at_period_end: boolean;
  /** Gives the level now */
  active: boolean;
  created_at: string;
}

export interface MemberDetail {
  member: AdminMember;
  /** `[members.purchase].enabled`: purchases and subscriptions are listed */
  purchase_enabled?: boolean;
  purchases?: MemberPurchase[];
  subscriptions?: MemberSubscription[];
  /** The levels that can be granted, lowest first (`[members].levels`) */
  levels: string[];
  orders: MemberOrderSummary[];
  /** Forum activity; null when the forum is off. Threads are counted again in posts (the opening post) */
  forum: { threads: number; posts: number } | null;
}

export interface ShopConfig {
  enabled: boolean;
  /** `[members].enabled`: the Members screen is shown */
  members_enabled?: boolean;
  /** `[members].levels`, lowest first: the choices of an article's "who can read it" */
  member_levels?: string[];
  /** `[members.purchase].enabled`: an article can have a price to buy it alone */
  purchase_enabled?: boolean;
  /** `[members.purchase].currency`: the currency of `purchase_price` (lower case, minor unit) */
  purchase_currency?: string;
  /** `[commerce.reviews].enabled`: the Reviews screen is shown */
  reviews_enabled?: boolean;
  /** ISO 4217 code in lower case; amounts are in its minor unit */
  currency: string;
  /** Content type of products (`product`) */
  product_type: string;
  /** `manual` / `stripe`, or null when the shop is disabled */
  provider: string | null;
}

export interface PluginCapabilities {
  network?: { allowed_domains: string[] } | null;
  storage?: { kv_namespace: string } | null;
  hooks: string[];
  /** Hosts whose `<iframe>`s the plugin's blocks may embed (also added to the CSP `frame-src`) */
  embed?: { frame_domains: string[]; site_domains?: boolean } | null;
  /** Hosts the plugin adds to the Content-Security-Policy, by directive (`script_domains` → `script-src`) */
  csp?: {
    script_domains?: string[];
    style_domains?: string[];
    connect_domains?: string[];
    frame_domains?: string[];
    img_domains?: string[];
  } | null;
  /** The plugin adds inline scripts to the page (`PageRenderContext.scripts`); the host drops them without this */
  inline_scripts?: boolean;
  /** The plugin adds scripts from paths on this site, such as its own `/plugins/<name>/assets/` */
  local_scripts?: boolean;
}

export interface PluginResourceLimits {
  max_memory_mb: number;
  max_fuel_units: number;
  execution_timeout_ms: number;
}

/** A name, or a name with contact details */
export type PackageAuthor = string | { name: string; email?: string; url?: string };

export type PluginSettingType =
  'string' | 'text' | 'url' | 'number' | 'boolean' | 'select' | 'color';

/** A setting a plugin declares in its manifest (`settings`); the value is stored as a string */
export interface PluginSettingDefinition {
  key: string;
  type: PluginSettingType;
  label: LocalizedText;
  description?: LocalizedText;
  /** What the plugin uses while the setting is empty (shown as the placeholder; never saved) */
  default?: unknown;
  options?: { value: string; label: LocalizedText }[];
  min?: number;
  max?: number;
  max_length?: number;
  placeholder?: LocalizedText;
}

export interface PluginManifest {
  name: string;
  version: string;
  display_name?: string;
  description?: string;
  author?: PackageAuthor;
  license?: string;
  homepage?: string;
  capabilities: PluginCapabilities;
  resource_limits: PluginResourceLimits;
  /** Settings Admin Studio shows as form fields (the others stay in the key/value list) */
  settings?: PluginSettingDefinition[];
}

export interface PluginInfo {
  /** Install directory name (`plugins/<name>/`) */
  name: string;
  /** Null when the plugin is not installed or its manifest cannot be read */
  manifest: PluginManifest | null;
  /** In the enabled list (hooks run in that order) */
  is_enabled: boolean;
  is_installed: boolean;
  /** Why the plugin cannot be enabled (not installed, invalid manifest, ...) */
  problem?: string;
  settings?: Record<string, string>;
}

/** `GET /api/v1/plugins/order`: the enabled plugins in hook order */
export interface PluginOrder {
  enabled: string[];
  /** `[plugins].enabled` of the configuration file */
  configured: string[];
  /** The list was changed in Admin Studio (saved in the database, overrides `configured`) */
  customized: boolean;
}

/** A redirect rule (`/api/v1/redirects`): visitors of a missing page `from` are sent to `to` */
export interface Redirect {
  id: string;
  /** Old path, without the base path */
  from: string;
  /** A path of the site (the base path is added) or an http(s) URL */
  to: string;
  /** 301 (permanent) or 302 (temporary) */
  status: number;
  /** Kept automatically when a published slug changed */
  auto: boolean;
  created_at: string;
  updated_at: string;
}

export type NewsletterStatus = 'pending' | 'active' | 'unsubscribed';

/** A newsletter subscriber (`/api/v1/newsletter/subscribers`); the link tokens never leave the server */
export interface NewsletterSubscriber {
  id: string;
  email: string;
  status: NewsletterStatus;
  ip: string | null;
  created_at: string;
  confirmed_at: string | null;
  unsubscribed_at: string | null;
}

export interface NewsletterCounts {
  pending: number;
  active: number;
  unsubscribed: number;
}

/** One time published content was sent to the subscribers (`/api/v1/newsletter/issues`) */
export interface NewsletterIssue {
  id: string;
  content_type: string;
  content_id: string;
  title: string;
  url: string;
  recipients: number;
  created_at: string;
  created_by: string | null;
}

export type NoticeStyle = 'info' | 'success' | 'warning' | 'alert';

/** A site notice (`/api/v1/notices`): a banner on every public page during its period */
export interface Notice {
  id: string;
  message: string;
  /** A path of the site or an http(s) URL; empty for no link */
  link_url: string;
  /** Empty uses the theme's default wording */
  link_label: string;
  style: NoticeStyle;
  /** RFC 3339; null for "right away" / "no end" */
  start_at: string | null;
  end_at: string | null;
  dismissible: boolean;
  enabled: boolean;
  /** Where it is now: shown, waiting for its start, past its end, or switched off */
  status: 'active' | 'scheduled' | 'expired' | 'disabled';
  created_at: string;
  updated_at: string;
}

export interface NoticePayload {
  message: string;
  link_url: string;
  link_label: string;
  style: NoticeStyle;
  start_at: string | null;
  end_at: string | null;
  dismissible: boolean;
  enabled: boolean;
}

export interface ScheduleItem {
  id: string;
  content_type: string;
  title: string;
  slug: string;
  status: ContentStatus;
  published_at?: string | null;
  unpublish_at?: string | null;
  author_id?: string | null;
  updated_at: string;
}

export interface ScheduleResponse {
  items: ScheduleItem[];
  total: number;
}

export interface ProductVariant {
  id: string;
  product_id: string;
  sku: string | null;
  title: string;
  price_override: number | null;
  stock: number | null;
  attributes: Record<string, string>;
  position: number;
  created_at: string;
  updated_at: string;
}

/** The name and the attribute labels of a variant in one language (price, stock and SKU are shared) */
export interface VariantTranslation {
  variant_id: string;
  locale: string;
  title: string;
  /** Labels by the attribute keys of the source variant (an attribute with no label stays as the source) */
  attributes: Record<string, string>;
  updated_at: string;
}

export interface UpsertVariantPayload {
  id?: string;
  sku?: string | null;
  title: string;
  price_override?: number | null;
  stock?: number | null;
  attributes?: Record<string, string>;
  position?: number;
}

/** Moderation status of a reader's comment */
export type CommentStatus = 'pending' | 'approved' | 'spam' | 'trash';

/** A comment as Admin Studio sees it (`GET /api/v1/comments`) */
export interface AdminComment {
  id: string;
  content_type: string;
  content_id: string;
  /** The content the comment is on (`null` once that content is deleted) */
  content: { title: string; slug: string; url: string; comments_open: boolean } | null;
  parent_id: string | null;
  /** Name of the person this comment replies to */
  parent_author: string | null;
  author_name: string;
  author_email: string;
  /** Username when an Admin Studio user wrote it (a staff reply) */
  author_user_id: string | null;
  body: string;
  status: CommentStatus;
  ip: string | null;
  user_agent: string | null;
  notify_replies: boolean;
  created_at: string;
  updated_at: string;
}

export interface CommentPage {
  comments: AdminComment[];
  total: number;
  /** Comments per status, over all comments */
  counts: Record<CommentStatus, number>;
}

export interface CommentPolicy {
  /** Comments wait for approval before they are published */
  require_approval: boolean;
  /** While approval is on, people with an approved comment (same name and email) skip the wait */
  auto_approve_known: boolean;
}

/** `GET` / `PUT /api/v1/comments/settings` */
export interface CommentSettings {
  /** The values in effect */
  policy: CommentPolicy;
  /** Values changed from Admin Studio (`null`: the configuration file's value) */
  overrides: { require_approval: boolean | null; auto_approve_known: boolean | null };
  /** `[comments.moderation]` in the configuration file */
  defaults: CommentPolicy;
  /** Content types that accept comments (`[comments].content_types`) */
  content_types?: string[];
}

/** Bulk action on comments: a new status, or `delete` (permanently) */
export type CommentBulkAction = CommentStatus | 'delete';

// =========================================================================
// Forum (掲示板モデレーション)
// =========================================================================

/** Who can read and post in a category: everyone, signed-in members (and staff), or staff only */
export type ForumCategoryVisibility = 'public' | 'members' | 'staff';

export interface ForumCategory {
  id: string;
  slug: string;
  name: string;
  description: string;
  position: number;
  visibility: ForumCategoryVisibility;
  created_at: string;
  updated_at: string;
}

export interface CreateForumCategoryPayload {
  slug: string;
  name: string;
  description: string;
  position: number;
  visibility: ForumCategoryVisibility;
}

export interface UpdateForumCategoryPayload {
  slug: string;
  name: string;
  description: string;
  position: number;
  visibility: ForumCategoryVisibility;
}

/** Who wrote a forum post: a CMS account or a member account (nobody for a visitor, or a member who left) */
export type ForumAuthorKind = 'staff' | 'member';

export interface ForumThread {
  id: string;
  category_id: string;
  title: string;
  author_id: string | null;
  author_kind?: ForumAuthorKind | null;
  author_name: string;
  is_pinned: boolean;
  is_locked: boolean;
  status?: CommentStatus;
  post_count: number;
  last_post_at: string;
  created_at: string;
  updated_at: string;
}

export interface ForumPost {
  id: string;
  thread_id: string;
  post_number: number;
  author_id: string | null;
  author_kind?: ForumAuthorKind | null;
  author_name: string;
  body: string;
  reply_to_post_id: string | null;
  reply_to_number: number | null;
  status?: CommentStatus;
  is_deleted: boolean;
  ip: string | null;
  user_agent: string | null;
  created_at: string;
  updated_at: string;
}

export interface ForumReport {
  id: string;
  target_type: 'thread' | 'post';
  target_id: string;
  thread_id: string;
  reason: string;
  reporter_id: string | null;
  reporter_ip: string | null;
  status: 'open' | 'resolved' | 'dismissed';
  resolved_by: string | null;
  created_at: string;
  updated_at: string;
}

export interface ForumModerationSettings {
  policy: CommentPolicy;
  overrides: { require_approval: boolean | null; auto_approve_known: boolean | null };
  defaults: CommentPolicy;
  config: {
    require_approval: boolean;
    auto_approve_known: boolean;
    max_links: number;
    hold_words: string[];
    spam_words: string[];
    max_per_ip_per_hour: number;
  };
}

/** A value's totals in `GET /api/v1/analytics/summary` (a page, a referrer host or a device type) */
export interface AnalyticsTotal {
  /** The page path, referrer host ('' = direct / no referrer) or device (`desktop` / `mobile` / `tablet`) */
  value: string;
  pageviews: number;
  visitors: number;
}

/** One day in `GET /api/v1/analytics/summary` */
export interface AnalyticsDay {
  /** `YYYY-MM-DD` (UTC) */
  day: string;
  pageviews: number;
  visitors: number;
}

/** Comparison with the previous period in `GET /api/v1/analytics/summary` */
export interface AnalyticsComparison {
  from: string;
  to: string;
  pageviews: number;
  visitors: number;
  pageviews_change_pct: number | null;
  visitors_change_pct: number | null;
}

/** `GET /api/v1/analytics/summary` (404 when [analytics] is disabled) */
export interface AnalyticsSummary {
  from: string;
  to: string;
  pageviews: number;
  /** The sum of each day's unique visitors (the same person on two days counts twice) */
  visitors: number;
  /** Every day of the range, oldest first (0 for days without visits) */
  daily: AnalyticsDay[];
  top_pages: AnalyticsTotal[];
  /** Entry page views from other sites; '' is direct visits */
  top_referrers: AnalyticsTotal[];
  devices: AnalyticsTotal[];
  top_utm_sources: AnalyticsTotal[];
  top_utm_campaigns: AnalyticsTotal[];
  top_utm_mediums: AnalyticsTotal[];
  top_search_queries: AnalyticsTotal[];
  top_search_empty: AnalyticsTotal[];
  previous?: AnalyticsComparison | null;
}

/** A field of a contact form (`[[contact.forms.fields]]` in the configuration file) */
export interface ContactFieldConfig {
  name: string;
  label: string;
  type: 'text' | 'email' | 'tel' | 'textarea' | 'select' | 'checkbox' | 'file';
  required: boolean;
  placeholder: string;
  options: string[];
  max_length: number | null;
}

/** `GET /api/v1/contact/forms` (404 when [contact] is disabled) */
export interface ContactForm {
  /** Name used by the block and the URL (`/contact/{name}`) */
  name: string;
  title: string;
  /** Public page path (with the base path) */
  path: string;
  fields: ContactFieldConfig[];
  auto_reply: boolean;
}

/** `GET /api/v1/widgets` — static widgets placed under `[paths].widgets_dir` */
export interface WidgetSummary {
  name: string;
}

export type ContactStatus = 'new' | 'read' | 'done' | 'spam';

/** A file attached to a contact message (downloaded through the API; it has no public URL) */
export interface ContactAttachment {
  filename: string;
  size: number;
  content_type: string;
}

/** One answered field of a contact message (checkboxes are `yes` or empty; files carry the file name) */
export interface ContactFieldValue {
  name: string;
  label: string;
  value: string;
  file?: ContactAttachment;
}

/** A message in the contact inbox (`GET /api/v1/contact/messages`) */
export interface ContactMessage {
  id: string;
  form: string;
  /** The form's title (its name when the form is no longer configured) */
  form_title: string;
  name: string;
  email: string;
  subject: string;
  fields: ContactFieldValue[];
  status: ContactStatus;
  ip: string | null;
  user_agent: string | null;
  created_at: string;
  updated_at: string;
}

export interface ContactMessagePage {
  messages: ContactMessage[];
  total: number;
  /** Messages per status (all forms) */
  counts: Partial<Record<ContactStatus, number>>;
}

export interface BrokenLinkItem {
  id: string;
  content_type: string;
  content_id: string;
  content_title: string;
  content_slug: string;
  target_url: string;
  is_external: boolean;
  status_code: number | null;
  error_message: string | null;
}

export interface BrokenLinksReport {
  last_scanned_at: string | null;
  total_links_checked: number;
  broken_count: number;
  items: BrokenLinkItem[];
}

export interface BrokenLinksStatusResponse {
  is_scanning: boolean;
  report: BrokenLinksReport;
}

// =========================================================================
// Setup (初期データ構築・Web インストーラ)
// =========================================================================

export interface SetupStatusResponse {
  initialized: boolean;
  requires_setup: boolean;
}

export interface SetupPayload {
  setup_token: string;
  site_title: string;
  admin_username: string;
  admin_password: string;
  admin_email?: string | null;
  admin_display_name?: string | null;
  create_sample_data?: boolean;
}

export interface SetupResponse {
  success: boolean;
  admin_user_id: string;
  admin_username: string;
  site_title: string;
  sample_article_id?: string | null;
  sample_page_id?: string | null;
}

export interface QueryGroupBy {
  field: string;
  bucket?: 'day' | 'month' | 'year';
  as?: string;
}

export interface QuerySelectItem {
  fn: 'count' | 'sum' | 'avg' | 'min' | 'max';
  field?: string;
  as: string;
}

export interface QueryOrderBy {
  field: string;
  dir: 'asc' | 'desc';
}

export interface QueryItem {
  name: string;
  from: string;
  mode: 'aggregate' | 'list';
  where: Record<string, Record<string, unknown>>;
  group_by: QueryGroupBy[];
  select: QuerySelectItem[];
  order_by: QueryOrderBy[];
  limit?: number | null;
  rows: Array<Record<string, unknown>>;
}

export interface QueriesResponse {
  timezone: string;
  queries: QueryItem[];
  total: number;
}

/** `plugin` or `theme` (package store) */
export type StorePackageKind = 'plugin' | 'theme';

/** A version of a store package (`GET /api/v1/store/packages`) */
export interface StoreVersion {
  version: string;
  min_aegis_version?: string;
  /** Copy of the manifest's `capabilities` (plugins), or `{ csp }` (themes) */
  capabilities: Record<string, unknown>;
  url: string;
  sha256: string;
  size: number;
  public_key: string;
  /** Runs on this server (`min_aegis_version`) */
  compatible: boolean;
}

/** A package listed by a store catalog */
export interface StorePackage {
  /** Name of the catalog it was listed in (`[[store.catalogs]].name`) */
  catalog: string;
  id: string;
  kind: StorePackageKind;
  name: string;
  description: string;
  publisher: string;
  license?: string;
  /** Marked as recommended by the catalog (listed first while not installed) */
  recommended: boolean;
  /** Installed version (omitted when not installed) */
  installed_version?: string;
  /** Newest version that runs on this server */
  latest_compatible?: string;
  /**
   * The installed package is signed with a key this catalog lists for it (same source).
   * Updates are offered only then
   */
  installed_from_catalog: boolean;
  /** What the installed version is allowed to do (`{ csp }` for themes), to show what an update adds */
  installed_capabilities?: Record<string, unknown>;
  /** Installed from this catalog, and `latest_compatible` is newer */
  update_available: boolean;
  /** Newest first */
  versions: StoreVersion[];
}

/** How fetching and verifying one catalog went */
export interface StoreCatalogStatus {
  name: string;
  url: string;
  ok: boolean;
  sequence?: number;
  generated_at?: string;
  expires_at?: string;
  /** Machine-readable reason when `ok` is false (`catalog_bad_signature`, ...) */
  code?: string;
  error?: string;
}

export interface StorePackagesResponse {
  catalogs: StoreCatalogStatus[];
  packages: StorePackage[];
}

/** `POST /api/v1/store/install` */
export interface StoreInstallRequest {
  catalog: string;
  kind: StorePackageKind;
  id: string;
  /** Newest compatible version when omitted */
  version?: string;
}

export interface StoreInstallResponse {
  catalog: string;
  kind: StorePackageKind;
  id: string;
  version: string;
}

/** An installed package with a newer version in a store catalog (`GET /api/v1/store/updates`) */
export interface StoreUpdate {
  catalog: string;
  kind: StorePackageKind;
  id: string;
  name: string;
  installed_version: string;
  latest_version: string;
}

/** How the update check went for one catalog */
export interface StoreUpdateCheckStatus {
  name: string;
  /** Compared with a verified catalog (fetched now or earlier) */
  ok: boolean;
  /** When the compared catalog was fetched (absent if never) */
  checked_at?: string;
  /** Why fetching failed this time; the earlier result is used when there is one */
  code?: string;
  error?: string;
}

export interface StoreUpdatesResponse {
  /** Automatic checks are on (`[store].check_updates`) */
  check_updates: boolean;
  catalogs: StoreUpdateCheckStatus[];
  updates: StoreUpdate[];
}
