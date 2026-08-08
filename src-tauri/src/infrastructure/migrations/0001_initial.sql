CREATE TABLE project_meta (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  name TEXT NOT NULL,
  site_title TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

CREATE TABLE source_indexes (
  id INTEGER PRIMARY KEY,
  url TEXT NOT NULL,
  same_domain INTEGER NOT NULL DEFAULT 0 CHECK (same_domain IN (0,1)),
  include_url_pattern TEXT,
  exclude_url_pattern TEXT,
  include_text_pattern TEXT,
  exclude_text_pattern TEXT,
  ignore_case_text INTEGER NOT NULL DEFAULT 0 CHECK (ignore_case_text IN (0,1)),
  max_links INTEGER CHECK (max_links IS NULL OR max_links > 0),
  delay_ms INTEGER NOT NULL DEFAULT 500 CHECK (delay_ms >= 0),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

CREATE TABLE source_documents (
  id INTEGER PRIMARY KEY,
  source_index_id INTEGER REFERENCES source_indexes(id) ON DELETE SET NULL,
  url TEXT NOT NULL UNIQUE,
  anchor_text TEXT NOT NULL DEFAULT '',
  latest_fetch_id INTEGER,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

CREATE TABLE source_fetches (
  id INTEGER PRIMARY KEY,
  source_document_id INTEGER NOT NULL REFERENCES source_documents(id) ON DELETE CASCADE,
  relative_path TEXT,
  sha256 TEXT,
  http_status INTEGER,
  content_type TEXT,
  charset TEXT,
  byte_length INTEGER NOT NULL DEFAULT 0 CHECK (byte_length >= 0),
  fetched_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  error_text TEXT
);

CREATE TABLE threads (
  id INTEGER PRIMARY KEY,
  source_document_id INTEGER UNIQUE REFERENCES source_documents(id) ON DELETE SET NULL,
  title TEXT NOT NULL,
  display_order INTEGER NOT NULL,
  legacy_thread_id INTEGER,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

CREATE TABLE posts (
  id INTEGER PRIMARY KEY,
  thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
  number INTEGER NOT NULL,
  name TEXT,
  trip TEXT,
  email TEXT,
  datetime_text TEXT,
  uid TEXT,
  body TEXT NOT NULL,
  source_present INTEGER NOT NULL DEFAULT 1 CHECK (source_present IN (0,1)),
  legacy_post_id INTEGER,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  UNIQUE(thread_id, number)
);

CREATE TABLE post_references (
  src_post_id INTEGER NOT NULL REFERENCES posts(id) ON DELETE CASCADE,
  reference_number INTEGER NOT NULL,
  dst_post_id INTEGER REFERENCES posts(id) ON DELETE SET NULL,
  PRIMARY KEY (src_post_id, reference_number)
);

CREATE TABLE episodes (
  id INTEGER PRIMARY KEY,
  seq INTEGER NOT NULL UNIQUE,
  title TEXT NOT NULL,
  slug TEXT NOT NULL UNIQUE,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);

CREATE TABLE episode_ranges (
  episode_id INTEGER NOT NULL REFERENCES episodes(id) ON DELETE CASCADE,
  start_post_id INTEGER NOT NULL REFERENCES posts(id),
  end_post_id INTEGER NOT NULL REFERENCES posts(id),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  PRIMARY KEY (episode_id, start_post_id, end_post_id)
);

CREATE TABLE episode_posts (
  episode_id INTEGER NOT NULL REFERENCES episodes(id) ON DELETE CASCADE,
  post_id INTEGER NOT NULL REFERENCES posts(id) ON DELETE CASCADE,
  display_order INTEGER NOT NULL,
  include INTEGER NOT NULL DEFAULT 1 CHECK (include IN (0,1)),
  is_header INTEGER NOT NULL DEFAULT 0 CHECK (is_header IN (0,1)),
  origin TEXT NOT NULL CHECK (origin IN ('range','manual','legacy')),
  edits_json TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  PRIMARY KEY (episode_id, post_id)
);

CREATE TABLE build_runs (
  id INTEGER PRIMARY KEY,
  started_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  completed_at TEXT,
  status TEXT NOT NULL CHECK (status IN ('running','succeeded','failed')),
  output_path TEXT NOT NULL,
  error_text TEXT
);

CREATE INDEX idx_source_documents_source_index ON source_documents(source_index_id);
CREATE INDEX idx_source_fetches_document_date ON source_fetches(source_document_id, fetched_at DESC);
CREATE INDEX idx_threads_display_order ON threads(display_order, id);
CREATE INDEX idx_posts_thread_number ON posts(thread_id, number);
CREATE INDEX idx_posts_uid ON posts(uid);
CREATE INDEX idx_posts_name ON posts(name);
CREATE INDEX idx_posts_source_present ON posts(thread_id, source_present);
CREATE INDEX idx_post_references_destination ON post_references(dst_post_id);
CREATE INDEX idx_episodes_seq ON episodes(seq, id);
CREATE INDEX idx_episode_posts_order ON episode_posts(episode_id, is_header DESC, display_order, post_id);

CREATE TRIGGER source_documents_latest_fetch_guard
BEFORE UPDATE OF latest_fetch_id ON source_documents
WHEN NEW.latest_fetch_id IS NOT NULL
 AND NOT EXISTS (
   SELECT 1 FROM source_fetches
   WHERE id = NEW.latest_fetch_id AND source_document_id = NEW.id
 )
BEGIN
  SELECT RAISE(ABORT, 'latest_fetch_id must belong to source document');
END;
