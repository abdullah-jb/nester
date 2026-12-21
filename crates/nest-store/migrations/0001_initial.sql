-- Schema version 1 (PLAN §6.6).
CREATE TABLE meta            (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE categories      (id TEXT PRIMARY KEY, name TEXT NOT NULL, parent_id TEXT REFERENCES categories(id));
CREATE TABLE parts (
  id TEXT PRIMARY KEY, code TEXT, name TEXT NOT NULL, category_id TEXT REFERENCES categories(id),
  tags TEXT NOT NULL DEFAULT '[]', notes TEXT NOT NULL DEFAULT '',
  current_rev INTEGER NOT NULL, archived INTEGER NOT NULL DEFAULT 0,
  is_filler INTEGER NOT NULL DEFAULT 0, filler_priority INTEGER, filler_max INTEGER,
  created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE TABLE part_revisions (
  part_id TEXT NOT NULL REFERENCES parts(id), rev INTEGER NOT NULL,
  geometry BLOB NOT NULL,
  shape_sig TEXT NOT NULL,
  symmetry INTEGER NOT NULL,
  mirror_symmetric INTEGER NOT NULL,
  area_mm2 REAL NOT NULL, net_area_mm2 REAL NOT NULL, bbox_w_mm REAL NOT NULL, bbox_h_mm REAL NOT NULL,
  cut_length_mm REAL NOT NULL, pierces INTEGER NOT NULL,
  overrides TEXT NOT NULL DEFAULT '{}',
  thumbnail BLOB, source_name TEXT, source_blob BLOB, source_hash TEXT,
  created_at TEXT NOT NULL,
  PRIMARY KEY (part_id, rev)
);
CREATE INDEX idx_part_revisions_sig ON part_revisions(shape_sig);
CREATE VIRTUAL TABLE parts_fts USING fts5(name, code, tags, notes, content='parts', content_rowid='rowid');
CREATE TRIGGER parts_ai AFTER INSERT ON parts BEGIN
  INSERT INTO parts_fts(rowid, name, code, tags, notes) VALUES (new.rowid, new.name, new.code, new.tags, new.notes);
END;
CREATE TRIGGER parts_ad AFTER DELETE ON parts BEGIN
  INSERT INTO parts_fts(parts_fts, rowid, name, code, tags, notes) VALUES ('delete', old.rowid, old.name, old.code, old.tags, old.notes);
END;
CREATE TRIGGER parts_au AFTER UPDATE ON parts BEGIN
  INSERT INTO parts_fts(parts_fts, rowid, name, code, tags, notes) VALUES ('delete', old.rowid, old.name, old.code, old.tags, old.notes);
  INSERT INTO parts_fts(rowid, name, code, tags, notes) VALUES (new.rowid, new.name, new.code, new.tags, new.notes);
END;
CREATE TABLE materials (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, thickness_mm REAL NOT NULL,
  density_kg_m3 REAL, price_per_kg REAL, spacing TEXT NOT NULL DEFAULT '{}',
  archived INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE presets (id TEXT PRIMARY KEY, name TEXT NOT NULL, settings TEXT NOT NULL, builtin INTEGER NOT NULL DEFAULT 0);
CREATE TABLE machine_profiles (id TEXT PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL, settings TEXT NOT NULL);
CREATE TABLE sheet_sizes (id TEXT PRIMARY KEY, width_mm REAL NOT NULL, length_mm REAL NOT NULL, label TEXT);
CREATE TABLE sheet_stock (
  id TEXT PRIMARY KEY, material_id TEXT NOT NULL REFERENCES materials(id), outline BLOB NOT NULL,
  width_mm REAL NOT NULL, length_mm REAL NOT NULL, qty INTEGER, is_remnant INTEGER NOT NULL DEFAULT 0,
  label TEXT, source_nest_id TEXT, created_at TEXT NOT NULL, archived INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE jobs (
  id TEXT PRIMARY KEY, name TEXT NOT NULL, customer TEXT, due_date TEXT, notes TEXT NOT NULL DEFAULT '',
  settings TEXT NOT NULL DEFAULT '{}', created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
  archived INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE job_items (
  id TEXT PRIMARY KEY, job_id TEXT NOT NULL REFERENCES jobs(id), part_id TEXT NOT NULL REFERENCES parts(id),
  part_rev INTEGER NOT NULL, material_id TEXT REFERENCES materials(id),
  qty_min INTEGER NOT NULL, qty_max INTEGER NOT NULL, qty_done INTEGER NOT NULL DEFAULT 0,
  priority INTEGER NOT NULL DEFAULT 0, settings TEXT NOT NULL DEFAULT '{}', sort_order INTEGER NOT NULL
);
CREATE TABLE nests (
  id TEXT PRIMARY KEY, job_id TEXT NOT NULL REFERENCES jobs(id), name TEXT NOT NULL,
  status TEXT NOT NULL,
  current_version INTEGER NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
  archived INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE nest_versions (
  nest_id TEXT NOT NULL REFERENCES nests(id), version INTEGER NOT NULL,
  settings_snapshot TEXT NOT NULL,
  solution BLOB NOT NULL,
  sheet_status TEXT NOT NULL DEFAULT '[]',
  stats TEXT NOT NULL, thumbnail BLOB, note TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL,
  PRIMARY KEY (nest_id, version)
);
CREATE TABLE nest_parts (nest_id TEXT NOT NULL, version INTEGER NOT NULL, part_id TEXT NOT NULL, qty INTEGER NOT NULL);
CREATE TABLE clusters (id TEXT PRIMARY KEY, name TEXT NOT NULL, content BLOB NOT NULL, thumbnail BLOB, created_at TEXT NOT NULL);
CREATE TABLE prompts_memory (prompt_id TEXT PRIMARY KEY, choice TEXT NOT NULL);
CREATE INDEX idx_job_items_job ON job_items(job_id);
CREATE INDEX idx_nests_job ON nests(job_id);
CREATE INDEX idx_nest_parts_part ON nest_parts(part_id);
