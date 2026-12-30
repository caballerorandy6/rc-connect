-- El fax llega al correo con el documento adjunto, como en el servicio que las clínicas usan hoy.
-- Cada clínica puede quitarlo en Ajustes; entonces el aviso solo dice que ha llegado.
ALTER TABLE locations ALTER COLUMN fax_attach SET DEFAULT true;
UPDATE locations SET fax_attach = true;
