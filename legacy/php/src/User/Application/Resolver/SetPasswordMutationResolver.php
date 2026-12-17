<?php

declare(strict_types=1);

namespace App\User\Application\Resolver;

use ApiPlatform\GraphQl\Resolver\MutationResolverInterface;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\User\Application\Factory\SetPasswordCommandFactoryInterface;
use App\User\Application\MutationInput\SetPasswordMutationInput;
use App\User\Application\Validator\MutationInputValidator;
use Symfony\Bundle\SecurityBundle\Security;

final readonly class SetPasswordMutationResolver implements
    MutationResolverInterface
{
    public function __construct(
        private CommandBusInterface $commandBus,
        private MutationInputValidator $validator,
        private SetPasswordCommandFactoryInterface $commandFactory,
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

        $this->validator->validate(new SetPasswordMutationInput(
            $args['newPassword'] ?? null,
            $args['twoFactorCode'] ?? null
        ));

        $this->commandBus->dispatch($this->commandFactory->create(
            $item,
            $args['newPassword'],
            $this->resolveCurrentSessionId(),
            $args['twoFactorCode'] ?? null
        ));

        return $item;
    }

    private function resolveCurrentSessionId(): string
    {
        $sid = $this->security->getToken()?->getAttribute('sid');

        return is_string($sid) ? $sid : '';
    }
}
