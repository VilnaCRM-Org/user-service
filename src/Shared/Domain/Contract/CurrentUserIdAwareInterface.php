<?php

declare(strict_types=1);

namespace App\Shared\Domain\Contract;

interface CurrentUserIdAwareInterface
{
    /**
     * Id of the user the validated input is about, when known without a route.
     */
    public function currentUserId(): ?string;
}
