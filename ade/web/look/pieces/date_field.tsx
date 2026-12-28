import { Input } from "@rokartur/ui/input";
import "../../src/sidebar.css";

const none = () => {};

export default () => (
  <div style={{ display: "grid", gridTemplateColumns: "280px 280px", gap: 16, padding: 24, alignItems: "start" }}>
    <Input type="date" label="Day" value="2027-01-02" onChange={none} />
    <Input type="datetime-local" label="Day and time" value="2027-01-02T09:05" onChange={none} />
    <Input type="datetime-local" label="Empty" value="" onChange={none} />
    <Input type="date" label="Wrong" value="" onChange={none} error="Pick the day." />
    <Input type="date" label="Off" value="2027-01-02" onChange={none} disabled />
    <div className="sb-dialog-row text-sm">
      <label className="sb-field">
        <span>Date</span>
        <input className="sb-input" type="date" value="2027-01-02" onChange={none} />
      </label>
      <label className="sb-field">
        <span>Time</span>
        <input className="sb-input" type="time" value="09:00" onChange={none} />
      </label>
    </div>
  </div>
);
