<?php

declare(strict_types=1);

namespace App\Tests\Behat\UserGraphQLContext\Input;

final readonly class UpdateUserProfileGraphQLMutationInput extends GraphQLMutationInput
{
    public function __construct(
        private string $id,
        private string $password,
        private ?string $initials = null,
        private ?string $newPassword = null
    ) {
    }

    /**
     * @return array<string, string>
     */
    #[\Override]
    public function toArray(): array
    {
        return array_filter(
            [
                'id' => $this->id,
                'password' => $this->password,
                'initials' => $this->initials,
                'newPassword' => $this->newPassword,
            ],
            static fn (?string $value): bool => $value !== null
        );
    }
}
