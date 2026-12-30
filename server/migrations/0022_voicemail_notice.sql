-- A quién se avisa por correo cuando alguien deja un mensaje de voz en la clínica.
ALTER TABLE locations ADD COLUMN voicemail_email text;
