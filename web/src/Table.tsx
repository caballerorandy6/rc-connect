import { Fragment, type ReactNode } from "react";
import { Empty } from "./Empty";

interface TableProps {
  title: string;
  /** Es lo principal de la pantalla y su título, el de la página. */
  main?: boolean;
  help?: string;
  /** Lo que decide qué filas se ven: va entre la explicación y la tabla. */
  filter?: ReactNode;
  empty: string;
  /** Qué pasará aquí, o qué hacer, cuando no hay filas. */
  emptyHelp?: string;
  /** Lo que saca del vacío, como «Quitar filtros». */
  emptyAction?: ReactNode;
  /** La tabla es corta y acompaña a un formulario o a unas cifras: toma su misma anchura. */
  reading?: boolean;
  /** El día de cada fila, por su clave: en el móvil se dice una vez, encima de las filas de ese día. */
  groups?: Record<string, string>;
  /** La columna que solo dice el día: con las filas agrupadas, en el móvil sobra. */
  dayColumn?: string;
  /** Lo que cierra la lista, como «Ver más». */
  footer?: ReactNode;
  head: string[];
  /** Columna con texto largo, que puede ocupar varias líneas. */
  textColumn?: string;
  /** Columnas de cifras, alineadas a la derecha para poder compararlas. */
  numbers?: string[];
  /** Cada fila empieza por su clave, que no se muestra. */
  rows: [string, ...ReactNode[]][];
  /** La columna de los botones de cada fila: va al final y su título no se ve, solo se lee. */
  actions?: string;
  /** Cómo se apila en el móvil: `people` es una lista compacta de personas, sin etiquetas. */
  className?: string;
  /** Lo que se enseña debajo de una fila, a todo el ancho. */
  expanded?: { key: string; content: ReactNode } | null;
}

export function Table({ title, main, help, filter, empty, emptyHelp, emptyAction, reading, groups, dayColumn, footer, head, textColumn, numbers, actions, className, rows, expanded }: TableProps) {
  const Heading = main ? "h1" : "h2";
  const kind = (label?: string) =>
    label === textColumn ? "text" : label && label === actions ? "act" : label && label === dayColumn ? "day-cell" : label && numbers?.includes(label) ? "number" : undefined;
  const classes = ["table", className, groups && "grouped"].filter(Boolean).join(" ");
  return (
    <section className={reading ? "reading" : undefined}>
      <Heading>{title}</Heading>
      {help && <p className="help">{help}</p>}
      {filter}
      {rows.length === 0 ? (
        <Empty title={empty} help={emptyHelp}>
          {emptyAction}
        </Empty>
      ) : (
        <div className={classes} role="region" aria-label={title} tabIndex={0}>
          <table>
            <thead>
              <tr>
                {head.map((label) => (
                  <th key={label} scope="col" className={kind(label)}>
                    {label === actions ? <span className="unseen">{label}</span> : label}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows.map(([key, ...cells], at) => (
                <Fragment key={key}>
                  {groups?.[key] && groups[key] !== groups[rows[at - 1]?.[0] ?? ""] && (
                    // Oculta en la tabla, donde cada fila ya trae su fecha; la hoja de estilos la enseña en el móvil.
                    <tr className="group" hidden>
                      <th colSpan={head.length} scope="rowgroup">
                        {groups[key]}
                      </th>
                    </tr>
                  )}
                  <tr>
                    {cells.map((cell, index) => (
                      <td key={head[index]} className={kind(head[index])} data-label={head[index]}>
                        {cell}
                      </td>
                    ))}
                  </tr>
                  {expanded?.key === key && (
                    <tr className="expanded">
                      <td colSpan={head.length}>{expanded.content}</td>
                    </tr>
                  )}
                </Fragment>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {footer}
    </section>
  );
}
