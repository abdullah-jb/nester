-- Schema version 2 (PLAN §6.6 planned additions): category order (T6.6) and filler data (F1.2).
ALTER TABLE categories ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0;
ALTER TABLE parts ADD COLUMN filler_active INTEGER NOT NULL DEFAULT 1;
ALTER TABLE parts ADD COLUMN filler_max_per_sheet INTEGER;
ALTER TABLE parts ADD COLUMN filler_needed INTEGER;
ALTER TABLE parts ADD COLUMN filler_materials TEXT NOT NULL DEFAULT '[]';
CREATE TABLE job_fillers (
  job_id TEXT NOT NULL REFERENCES jobs(id), part_id TEXT NOT NULL REFERENCES parts(id),
  enabled INTEGER NOT NULL DEFAULT 1, max_per_sheet INTEGER, max_per_job INTEGER,
  PRIMARY KEY (job_id, part_id)
);
CREATE INDEX idx_parts_category ON parts(category_id);
CREATE INDEX idx_job_items_part ON job_items(part_id);
