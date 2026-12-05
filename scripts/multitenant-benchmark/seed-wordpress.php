<?php
global $wpdb;
$post_body = '';
for ($block = 0; $block < 6; $block++) {
    $paragraph = trim(str_repeat('Static publishing with separate sites, a shared service, and a predictable response for each visitor. ', 6));
    $post_body .= "<!-- wp:paragraph -->\n<p>$paragraph</p>\n<!-- /wp:paragraph -->\n";
}
wp_cache_flush();
$count = (int) getenv('BENCH_BLOGS') ?: 100;
for ($site = 0; $site < $count; $site++) {
    $blog_id = wpmu_create_blog("s{$site}.bench.test", '/', "Tenant benchmark {$site}", 1);
    if (is_wp_error($blog_id)) {
        WP_CLI::error($blog_id);
    }
    switch_to_blog($blog_id);
    // Keep setup writes atomic and avoid a durability flush for each fixture row.
    if ($wpdb->query('START TRANSACTION') === false) {
        WP_CLI::error("Could not start fixture writes in blog {$site}");
    }
    wp_defer_term_counting(true);
    wp_defer_comment_counting(true);
    update_option('permalink_structure', '/articles/%postname%');
    delete_option('rewrite_rules');
    update_option('posts_per_page', 10);
    wp_delete_post(1, true); // The freshly initialized subsite's sample post.
    $categories = [];
    for ($category = 0; $category < 10; $category++) {
        $term = wp_insert_term("Category {$category}", 'category');
        if (is_wp_error($term)) {
            WP_CLI::error($term);
        }
        $categories[] = $term['term_id'];
    }
    for ($article = 0; $article < 100; $article++) {
        $id = wp_insert_post([
            'post_type' => 'post',
            'post_author' => 1,
            'post_status' => $article % 10 === 9 ? 'draft' : 'publish',
            'post_title' => "Article {$article}: Benchmark content",
            'post_name' => "bench-article-{$article}",
            'post_excerpt' => 'Static publishing with separate sites and a predictable response for each visitor.',
            'post_content' => $post_body,
            'post_category' => [$categories[$article % 10]],
        ], true);
        if (is_wp_error($id)) {
            WP_CLI::error($id);
        }
    }
    $posts = wp_count_posts('post');
    if ($posts->publish != 90 || $posts->draft != 10) {
        WP_CLI::error("Unexpected post counts in blog {$site}");
    }
    wp_defer_term_counting(false);
    wp_defer_comment_counting(false);
    if ($wpdb->query('COMMIT') === false) {
        WP_CLI::error("Could not commit posts in blog {$site}");
    }
    restore_current_blog();
    wp_cache_flush();
    if (($site + 1) % 10 === 0) {
        WP_CLI::log('Seeded ' . ($site + 1) . ' blogs');
    }
}
WP_CLI::success("{$count} blogs seeded, " . strlen($post_body) . ' bytes per post');
