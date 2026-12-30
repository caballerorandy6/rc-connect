import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { DateField } from "./DateField";
import { FilePicker } from "./FilePicker";
import { Field, Form } from "./Form";
import { type Locale, messages } from "./i18n";
import { TimeField } from "./TimeField";

function show(locale: Locale = "es") {
  const sent = vi.fn();
  const t = messages[locale];
  render(
    <Form
      t={t}
      aria-label="Prueba"
      onSubmit={(event) => {
        event.preventDefault();
        sent(Object.fromEntries(new FormData(event.currentTarget)));
      }}
    >
      <Field label="Nombre">
        <input name="name" required data-missing={t.fix.missingName} />
      </Field>
      <Field label="Correo">
        <input name="email" type="email" required aria-describedby="ayuda" />
      </Field>
      <p id="ayuda">Solo para avisos.</p>
      <Field label="Código">
        <input name="code" pattern="[0-9]{6}" data-mismatch={t.fix.code} />
      </Field>
      <Field label="Día">
        <DateField locale={locale} name="day" required defaultValue="2026-12-16" />
      </Field>
      <Field label="Hora">
        <TimeField locale={locale} name="time" required defaultValue="09:00" />
      </Field>
      <button type="submit">Enviar</button>
    </Form>,
  );
  return sent;
}

const problemOf = (label: string) => {
  const field = screen.getByLabelText(label);
  const ids = (field.getAttribute("aria-describedby") ?? "").split(" ");
  return ids.map((id) => document.getElementById(id)?.textContent).join(" | ");
};

test("dice lo que falta junto a cada campo, en español, y pone el foco en el primero", async () => {
  const sent = show();
  await userEvent.click(screen.getByRole("button", { name: "Enviar" }));
  expect(sent).not.toHaveBeenCalled();
  expect(problemOf("Nombre")).toBe("Escribe el nombre.");
  expect(problemOf("Correo")).toBe("Solo para avisos. | Escribe el correo.");
  expect(screen.getByLabelText("Nombre").getAttribute("aria-invalid")).toBe("true");
  expect(document.activeElement).toBe(screen.getByLabelText("Nombre"));
  // Lo que está bien no se marca.
  expect(screen.getByLabelText("Código").hasAttribute("aria-invalid")).toBe(false);
  expect(screen.getByLabelText("Día").hasAttribute("aria-invalid")).toBe(false);
  // El aviso del navegador no sale: el formulario no lo deja validar a él.
  expect(screen.getByRole("form", { name: "Prueba" }).hasAttribute("novalidate")).toBe(true);
});

test("al corregir un campo su aviso se va, y cuando todo está bien se envía", async () => {
  const sent = show();
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Enviar" }));
  await user.type(screen.getByLabelText("Nombre"), "Ana");
  expect(screen.getByLabelText("Nombre").hasAttribute("aria-invalid")).toBe(false);
  expect(screen.queryByText("Escribe el nombre.")).toBeNull();

  await user.type(screen.getByLabelText("Correo"), "ana");
  expect(problemOf("Correo")).toContain("Tiene que ser como nombre@clinica.com");
  await user.type(screen.getByLabelText("Correo"), "@clinica.com");
  expect(problemOf("Correo")).toBe("Solo para avisos.");

  await user.type(screen.getByLabelText("Código"), "12a");
  await user.click(screen.getByRole("button", { name: "Enviar" }));
  expect(problemOf("Código")).toBe("El código son 6 cifras, sin letras.");
  expect(document.activeElement).toBe(screen.getByLabelText("Código"));
  await user.clear(screen.getByLabelText("Código"));
  await user.click(screen.getByRole("button", { name: "Enviar" }));
  expect(sent).toHaveBeenCalledWith({ name: "Ana", email: "ana@clinica.com", code: "", day: "2026-12-16", time: "09:00" });
});

test("en inglés los avisos salen en inglés", async () => {
  show("en");
  await userEvent.click(screen.getByRole("button", { name: "Enviar" }));
  expect(problemOf("Correo")).toBe("Solo para avisos. | Enter the email.");
});

test("la hora se escribe como en las listas y viaja como «HH:MM»", async () => {
  const sent = show("en");
  const user = userEvent.setup();
  const time = screen.getByLabelText("Hora") as HTMLInputElement;
  expect(time.value).toBe("9:00 AM");
  await user.clear(time);
  await user.type(time, "430pm");
  await user.tab();
  expect(time.value).toBe("4:30 PM");
  await user.clear(time);
  await user.type(time, "25 xx");
  await user.type(screen.getByLabelText("Nombre"), "Ana");
  await user.type(screen.getByLabelText("Correo"), "ana@clinica.com");
  await user.click(screen.getByRole("button", { name: "Enviar" }));
  expect(problemOf("Hora")).toBe("That time is not clear. Write it like this: 9:30 AM.");
  expect(sent).not.toHaveBeenCalled();
  await user.clear(time);
  await user.type(time, "16:30");
  await user.click(screen.getByRole("button", { name: "Enviar" }));
  expect(sent.mock.calls[0]![0]).toMatchObject({ time: "16:30" });
});

test("el día se lee como en las listas, se escribe en el orden del idioma y viaja como «AAAA-MM-DD»", async () => {
  const sent = show();
  const user = userEvent.setup();
  const day = screen.getByLabelText("Día") as HTMLInputElement;
  expect(day.value).toBe("16 dic 2026");
  await user.clear(day);
  await user.type(day, "5/1/2027");
  await user.tab();
  expect(day.value).toBe("5 ene 2027");
  await user.type(screen.getByLabelText("Nombre"), "Ana");
  await user.type(screen.getByLabelText("Correo"), "ana@clinica.com");
  await user.click(screen.getByRole("button", { name: "Enviar" }));
  expect(sent.mock.calls[0]![0]).toMatchObject({ day: "2027-01-05" });

  await user.clear(day);
  await user.type(day, "pasado mañana");
  await user.click(screen.getByRole("button", { name: "Enviar" }));
  expect(problemOf("Día")).toBe("Esa fecha no se entiende. Escríbela así: 16/12/2026 o 16 dic.");
  expect(screen.getByRole("button", { name: "Abrir el calendario" })).toBeTruthy();
});

test("al cambiar de idioma, la hora y el día se vuelven a escribir en el otro", () => {
  const fields = (locale: Locale) => (
    <>
      <Field label="Día">
        <DateField locale={locale} defaultValue="2026-12-16" />
      </Field>
      <Field label="Hora">
        <TimeField locale={locale} value="16:30" />
      </Field>
    </>
  );
  const { rerender } = render(fields("es"));
  expect((screen.getByLabelText("Hora") as HTMLInputElement).value).toBe("16:30");
  rerender(fields("en"));
  expect((screen.getByLabelText("Hora") as HTMLInputElement).value).toBe("4:30 PM");
  expect((screen.getByLabelText("Día") as HTMLInputElement).value).toBe("Dec 16, 2026");
});

test("el botón de archivo habla el idioma de la aplicación y dice qué archivo hay elegido", async () => {
  const picker = (locale: Locale) => (
    <Form t={messages[locale]} aria-label="Archivo" onSubmit={(event) => event.preventDefault()}>
      <Field label="Documento">
        <FilePicker locale={locale} name="document" required accept=".pdf" />
      </Field>
      <button type="submit">Enviar</button>
      <button type="reset">Vaciar</button>
    </Form>
  );
  const { rerender, container } = render(picker("es"));
  expect(container.querySelector(".file-pick")!.textContent).toBe("Elegir archivoNingún archivo");
  await userEvent.click(screen.getByRole("button", { name: "Enviar" }));
  expect(problemOf("Documento")).toBe("Ningún archivo | Elige el archivo que quieres enviar.");

  await userEvent.upload(screen.getByLabelText("Documento"), new File(["%PDF-"], "informe.pdf", { type: "application/pdf" }));
  expect(container.querySelector(".file-pick")!.textContent).toBe("Cambiar archivoinforme.pdf");
  expect(problemOf("Documento")).toBe("informe.pdf");

  await userEvent.click(screen.getByRole("button", { name: "Vaciar" }));
  rerender(picker("en"));
  expect(container.querySelector(".file-pick")!.textContent).toBe("Choose fileNo file chosen");
});
