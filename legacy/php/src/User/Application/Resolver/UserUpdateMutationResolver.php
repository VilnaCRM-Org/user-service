<?php

declare(strict_types=1);

namespace App\User\Application\Resolver;

use ApiPlatform\GraphQl\Resolver\MutationResolverInterface;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\User\Application\Factory\UpdateUserCommandFactoryInterface;
use App\User\Application\Transformer\UpdateUserMutationInputTransformer;
use App\User\Application\Validator\MutationInputValidator;
use App\User\Domain\ValueObject\UserUpdate;
use Symfony\Bundle\SecurityBundle\Security;

final readonly class UserUpdateMutationResolver implements
    MutationResolverInterface
{
    public function __construct(
        private CommandBusInterface $commandBus,
        private MutationInputValidator $validator,
        private UpdateUserMutationInputTransformer $transformer,
        private UpdateUserCommandFactoryInterface $updateUserCommandFactory,
        private Security $security
    ) {
    }

    /**
     * @param array<string,string> $context
     */
    #[\Override]
    public function __invoke(?object $item, array $context): ?object
    {
        $args = $context['args']['input'];

        $user = $item;

        $this->validator->validate($this->transformer->transform($args, $user->getId()));

        $newEmail = $args['email'] ?? $user->getEmail();
        $newInitials = $args['initials'] ?? $user->getInitials();

        $this->commandBus->dispatch(
            $this->updateUserCommandFactory->create(
                $user,
                new UserUpdate(
                    $newEmail,
                    $newInitials,
                    $args['newPassword'] ?? null,
                    $args['password'] ?? null,
                    $args['twoFactorCode'] ?? null
                ),
                $this->resolveCurrentSessionId()
            )
        );

        return $user;
    }

    private function resolveCurrentSessionId(): string
    {
        $token = $this->security->getToken();
        if ($token === null) {
            return '';
        }

        $sid = $token->getAttribute('sid');

        return is_string($sid) ? $sid : '';
    }
}
