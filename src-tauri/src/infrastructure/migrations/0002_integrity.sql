CREATE TRIGGER source_documents_latest_fetch_insert_guard
BEFORE INSERT ON source_documents
WHEN NEW.latest_fetch_id IS NOT NULL
BEGIN
  SELECT RAISE(ABORT, 'latest_fetch_id cannot be assigned before source document creation');
END;
