#ifndef BROWSER_CORE_SYNC_RECORDS_H_
#define BROWSER_CORE_SYNC_RECORDS_H_

#include <memory>
#include <optional>
#include <string>
#include <string_view>

class Profile;

namespace syncer {
class DataTypeController;
}

namespace browser_core::sync_records {

// Syncs the app's records of |kind| (BC_SYNC_RECORDS_*) for |profile|.
std::unique_ptr<syncer::DataTypeController> Controller(Profile* profile, int kind);

// The key a record's bytes carry as their field 1, or nothing if they carry none.
std::optional<std::string> KeyOf(std::string_view bytes);

}

#endif
