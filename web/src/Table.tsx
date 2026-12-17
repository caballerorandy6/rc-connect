import { Fragment, type ReactNode } from "react";

interface TableProps {
  title: string;
  /** Es lo principal de la pantalla y su título, el de la página. */
  main?: boolean;
  help?: string;
  empty: string;
  head: string[];
  /** Columna con texto largo, que puede ocupar varias líneas. */
  textColumn?: string;
  /** Columnas de cifras, alineadas a la derecha para poder compararlas. */
  numbers?: string[];
  /** Cada fila empieza por su clave, que no se muestra. */
  rows: [string, ...ReactNode[]][];
  /** Lo que se enseña debajo de una fila, a todo el ancho. */
  expanded?: { key: string; content: ReactNode } | null;
}

export function Table({ title, main, help, empty, head, textColumn, numbers, rows, expanded }: TableProps) {
  const Heading = main ? "h1" : "h2";
  const kind = (label?: string) =>
    label === textColumn ? "text" : label && numbers?.includes(label) ? "number" : undefined;
  return (
    <section>
      <Heading>{title}</Heading>
      {help && <p className="help">{help}</p>}
      {rows.length === 0 ? (
        <p className="message">{empty}</p>
      ) : (
        <div className="table" role="region" aria-label={title} tabIndex={0}>
          <table>
            <thead>
              <tr>
                {head.map((label) => (
                  <th key={label} scope="col" className={kind(label)}>
                    {label}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows.map(([key, ...cells]) => (
                <Fragment key={key}>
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
    </section>
  );
}
