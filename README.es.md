# RC Connect

Teléfono de empresa y seguimiento de llamadas en una sola aplicación web bilingüe (español e inglés), pensada para redes de clínicas.

Cuando nadie contesta una llamada, se convierte en una tarea con responsable hasta que alguien llama al paciente. Dirección ve además qué campaña trajo cada llamada y cuánto devolvió.

[English version](README.md) · [Arquitectura, en inglés](docs/architecture.md)

![Recepción hablando con un paciente, con botones para silenciar, poner en espera y pasar la llamada](docs/img/call.png)

> **Estado:** demo local que funciona. Todas las personas, clínicas, teléfonos e importes son inventados. La voz entre navegadores es real; nada está conectado a la red telefónica.

## Qué hace

- **Teléfono en el navegador.** La llamada suena en varios puestos a la vez. Permite contestar, silenciar, poner en espera, pasar la llamada y ver qué compañeros están disponibles.
- **Buzón de voz.** A los 15 segundos, quien llama oye un aviso bilingüe de esa clínica y puede dejar un mensaje.
- **Horario y menú de opciones.** Cada clínica fija su semana y sus festivos. Mientras está cerrada no suena ningún puesto y quien llama oye un aviso. Un menú opcional lleva la facturación a su puesto y dice a recepción por qué llama el paciente.
- **Grabación de llamadas.** Viene desactivada y lo decide cada clínica. Quien llama oye antes un aviso. Solo escucha quien tiene permiso, y cada intento queda anotado. El audio se cifra al acabar y se borra a los 90 días.
- **Bandeja para recuperar llamadas.** Cada llamada perdida es una tarea con responsable, hora límite e historial de intentos.
- **Actividad.** Una sola lista con llamadas, devoluciones, correcciones, mensajes, fichas y listas vistas, audios escuchados, entradas, contraseñas incorrectas, cambios de cuota, importaciones y cambios de ajustes, y quién hizo cada cosa. Cada llamada abre su recorrido: quién contestó, cuánto sonó y quién la pasó. Cada responsable ve solo sus clínicas y nadie puede editarla.
- **Mensajes de texto (simulados).** Recepción escribe al paciente y lee su respuesta en la misma ficha. Si responde ALTO, ya no se le puede escribir. No se envía nada: los dos lados están en la demo.
- **Resultados por campaña.** Gasto, cobro neto y retorno. Si falta un coste, la aplicación lo dice; no lo cuenta como cero.
- **Permisos por empresa, clínica y rol.** Recepción solo ve su clínica. Marketing ve totales, nunca nombres ni teléfonos.
- **Avisos de errores sin datos personales.** Si se configura Sentry, solo recibe el tipo de error y en qué parte del programa ocurrió.

## Cómo probarlo

Hace falta Docker. La primera vez tarda unos minutos.

```bash
./demo          # arranca todo en http://localhost:4000
./demo stop     # la para y conserva los datos
./demo clean    # borra la base de datos de esta demo
```

1. Abre `http://localhost:4000` en Chrome y entra como **Lucía Ferrer**.
2. En otra pestaña, abre **Teléfono del paciente** y permite el micrófono.
3. Pulsa **Llamar a Clínica Jacaranda** y contesta en la pestaña de Lucía. Usa auriculares.

Las tecnologías, las pruebas y los límites conocidos están en la [versión en inglés](README.md).

© 2026 Randy Caballero. Publicado como proyecto de portafolio, sin licencia de código abierto.
